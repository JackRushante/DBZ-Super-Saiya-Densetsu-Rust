//! The extension commands of the scene language (M10, Task 3b): `flagx.set` (`$33`), `flagx.clear` (`$34`) and
//! `flagx.if` (`$35`), and the 2048 extended flags they use; `battle.with` (`$36`), `item.give` (`$37`),
//! `chapter.end` (`$38`), `battle.fleeable` (`$39`), `unit.set` (`$3A`) and `fly.to` (`$3B`). And what a pack's scene does that the original's does not: no
//! enemy flees its battles, and a `join` lists the member.
//!
//! The original engine has 51 commands. Its dispatcher indexes the table of them with the opcode, and the table has no
//! entry for `$33` and up, so a script that runs one would read past the table. The wrapper here takes the dispatch
//! before the table is indexed.
//!
//! The dispatcher (`docs/re/data/scenes.md`, "The commands"): `03:AC2B` runs each frame while a scene is on. When the
//! fetch bit (bit 6 of `state_1648`, `$1648`) is clear and the scene is on, the code at `03:AC41` runs the command in
//! `scene_op` (`$01D9`), which the fetch at `03:AC0B` put there, and `03:AC49` jumps through the table. A command
//! ends by jumping to `03:ACD7`, the common tail: it sets the fetch bit, clears `scene_op_state` (`$01DA`), and returns.
//! The operands are fetched one byte at a time by `03:AC1B`: the byte at `[$A5],Y`, with `Y` the offset `scene_offset`
//! (`$01DC`), which then moves on by one.
//!
//! The hook is at `03:AC41`. The accumulator is 8-bit there: the `AND #$40` at `03:AC38` is encoded with an 8-bit
//! immediate, the width the code assumes at that point, and the `BEQ` at `03:AC3A` that leads to `03:AC41` changes no
//! flag. The traces of the reference replays do not run that code (none of the eight trace runs reaches `03:AC41`),
//! so the widths are read from the code, not observed. The index registers are not read by the wrapper, and it reads
//! its bytes from memory, so they do not matter to it. Direct page is 0 (`$7E:00A5` is the script pointer): the traces
//! have `D = 0000` at every instruction they run.
//!
//! A command below `$33` declines: the wrapper resumes at its own entry, and the original runs, at no cost. A command of
//! `$33` to `$3B` that takes more than a frame keeps its step in `scene_op_state`, as the original's do, and goes on in
//! the original's own code (see [`Then`]). A command of `$33` to `$35` reads its operands as the engine reads them, moves `scene_offset` past the command, acts, and resumes at
//! `03:ACD7`, so the next command is fetched exactly as after one of the original's. `flagx.if` moves the offset to its
//! label as `ifflag` does (the label minus the low word of the pointer) when the flag is set, and past the command when it
//! is not. A code above `$3B` is not an extension: it moves past its opcode only, as a one-byte command.
//!
//! **`battle.with`.** Its first frame reads the characters (1 to 9 bytes, then `$FF`) and the group, keeps the party
//! (the nine records at `$7E:0B00`, the order at `$7E:0190`, the count at `$7E:01BB` and the records' wide BP parts of
//! the mod state) in the upper work RAM ([`KEPT`]), and makes the party the listed characters, in their order, each
//! with its own record and full HP and KI: the party's record, else the roster's (`$7E:2800`, 32 bytes a character)
//! when it holds that character, with the wide BP part of its snapshot. A character with neither is left out; with
//! none the command goes on past its label, as after a battle that was not won. Then it is the original's battle
//! (`$11`): the group in `$0EA3`, the battle's background in `$164B` (the command names none, so it is the one of the
//! map the party is on, `super::maps::battle_background`), and the rest of that command's first frame (`03:B01B`). Its
//! later frames are the original's own
//! (`03:B02A`): a won battle jumps to the label.
//!
//! It is a story fight, so no enemy flees it: bit 5 of `$0EA2` is set, as the scenes' effect at `03:BA71` does before the
//! original's story fights (the scene's `end` clears the byte, `03:ACFD`). Without it `01:F890` now and then lets the
//! enemies run before the first command, and that way back to the map does not pass the battle's end.
//!
//! The party comes back at the end of the battle ([`after_battle`], a hook at `05:97EA`), after the game has given the
//! EXP and before it chooses the mode: back to the map on a win, Game Over on a loss. So the map never shows the
//! chosen party. The fighters keep what the battle gave them: each one's record and wide BP part, as they are at the
//! end, go back to its own party slot, or, for one who was not in the party, to the roster (with the roster's flags)
//! and to its snapshot's wide part. Their wide levels are by character and are not kept aside. A battle that
//! goes on in the enemy's next form (`battle_phase` `$16`) keeps the fighters. A reset in the battle never reaches that
//! end, so the boot (`00:8000`) forgets the kept party ([`forget_battle`]); the save was not written in between. Any
//! other way back to the scene that skips the battle's end still restores the party, on the command's next frame.
//!
//! **`item.give`** adds the object with the game's own routine (`01:C671`: the id in `$1640`), called with a return to
//! the commands' tail. That routine takes room for granted, so with 24 entries the command gives nothing and shows the
//! game's "You can't carry any more." (message `$53`), waiting as the `text` command waits (`03:AE5E`).
//!
//! **`join` in a pack's scene.** The original's `join` (`$2B`, `03:B4A2`) takes the character's record from the roster into
//! the first free party slot and counts it (`$01BB`); the party list (`$0190`), which a save, a load and the effects that
//! change the party rebuild or read, it leaves as it was. The original's scripts and effects rebuild it themselves: the
//! effects with `03:E4D1`, a scene with the command `party` (`$31`) after the `join` (scene 34). In a pack's scene the
//! wrapper at `03:B4D3`, after the record is in its slot, rebuilds the list as `03:E4D1` does, so that the member is in
//! the party wherever the list is read. The record holds 24 bits of the BP: the member's slot also takes the high part of
//! the character's snapshot, where a character out of the party keeps it (a chapter's start gives it one at a high level).
//!
//! **`chapter.end`** writes the marker of a chapter's end (`super::chapter`), which the menu driver reports to the
//! application, and goes to the title as the Game Over screen does: no scene and no message left, and the boot
//! (`00:8000`).
//!
//! **No enemy flees a pack's story fight.** A battle a pack's scene (82 and up) starts, with `battle` (`$11`), `battle2`
//! (`$30`) or `battle.with`, is a story fight: on the command's first frame the wrapper sets bit 5 of `$0EA2`, as the
//! original's scripts do with an effect before their story fights (without it `01:F890` now and then lets the enemies run
//! before the first command, and the won label is never taken). A scene that wants the original's flight says so with
//! `battle.fleeable` (`$39`, the operands of `battle`): the bit is cleared and the command goes on as the original's
//! `battle`, which reads its operands itself.
//!
//! **`unit.set`** gives the party record of a character another unit id (`+01`: its commands, its class and its battle
//! picture), wherever in the party the character is. The record's slot is no fixed one: the game drops the knocked-out
//! members and moves the others up. A character who is not in the party is left alone.
//!
//! **`fly.to x, y`** flies the party on the map to the place `gomap` takes (the leader ends at `x + $80`, `y + $78`),
//! with the original's own flight: the move of `camera2` (`$27`), whose paths are a table of relative moves in the ROM,
//! none of which ends at a chosen place. Each frame the wrapper gives the original one more step towards the target,
//! along x first and then y, at the speed of the original's flights, and goes on at `$27`'s handler in its moving step:
//! the camera follows, and the walking figure faces the way it flies. The operands are read again every frame, and the
//! offset moves past them once the leader is there. The scene takes off and lands with the original's effects.
//!
//! **A battle in a pack's scene.** Two routines of a battle in a scene call a routine of the scene in progress,
//! through a table indexed by the scene id: at the battle's start (`03:D4C5`) and for its opening message
//! (`03:DAAA`). The tables have 80 entries, so the id of a pack's scene (82 and up) would jump anywhere. For an id past
//! them the wrappers here do what most entries do: nothing at the start (the `RTL` at `03:D4C4`), and the usual
//! opening message (`03:DB50`, as a battle outside a scene has it).
//!
//! The extended flags are 256 bytes at `$7F:FD00` (flag `n` is bit `n % 8` of byte `n / 8`). They are valid only while the
//! marker `SSDf` is at `$7F:FCFC`: without it every flag reads clear, and a set first clears the 256 bytes and writes the
//! marker. A clear without the marker writes nothing. A flag past 2047 is neither set nor cleared, and reads clear. The
//! bytes are work RAM above the save image and below the cheat block (`$7F:FF00`); the tests of this module scan the
//! reference replays for writes to `$7F:FCFC` to `$7F:FDFF`. They are not saved yet. The four bytes before the marker
//! (`$7F:FCF8` to `$7F:FCFB`) belong to the trigger dispatch (`mods::triggers`): the marker's first write clears them with
//! the bank, so a state left there before the marker was written is never read as valid.

use super::state::{self, BLOCK};
use ssd_oracle::Ctx;

/// `03:AC41`: the dispatch of the command in progress, before the table is indexed (see the module documentation).
pub(super) const DISPATCH_KEY: u32 = 0x03_AC41;
/// `03:ACD7`: the common tail of the commands. It sets the fetch bit and returns.
const TAIL: u32 = 0x03_ACD7;
/// `scene_op` (`$01D9`): the command in progress.
const SCENE_OP: u32 = 0x7E_01D9;
/// `scene_offset` (`$01DC`), a word: the position of the next byte of the script.
const SCENE_OFFSET: u32 = 0x7E_01DC;
/// The script pointer: a word at `$A5` (the address in the bank) and the bank at `$A7`.
const POINTER: u32 = 0x7E_00A5;
/// The first extension opcode, `flagx.set`.
const FIRST: u8 = 0x33;
/// The extended flags: 256 bytes at `$7F:FD00`, valid while the marker is at `$7F:FCFC`.
const FLAGS: u32 = 0x7F_FD00;
const FLAG_MARKER: u32 = 0x7F_FCFC;
/// The four spare bytes before the marker (`$7F:FCF8-FCFB`), cleared with it (see [`mark`]).
const SPARE: u32 = 0x7F_FCF8;
const SPARE_LEN: u32 = 4;
/// The marker of the extended flags.
const MARKER: [u8; 4] = *b"SSDf";
/// The number of extended flags.
const FLAG_COUNT: u16 = 2048;

/// `05:97EA`: in the end of a battle, after the party's records have their last values and before the game chooses
/// what follows (`05:97F3`).
pub(super) const BATTLE_END_KEY: u32 = 0x05_97EA;
/// `03:D4C5` and `03:DAAA`: where the battle's start and its opening message load the scene id for their tables.
pub(super) const SCENE_START_KEY: u32 = 0x03_D4C5;
pub(super) const SCENE_MESSAGE_KEY: u32 = 0x03_DAAA;
/// An `RTL` for the first, and the entry most scenes have in the second's table.
const SCENE_START_NONE: u32 = 0x03_D4C4;
const SCENE_MESSAGE_USUAL: u32 = 0x03_DB50;
/// The entries of the two tables.
const SCENE_ROUTINES: u8 = 80;
/// `scene_id` (`$01D8`).
const SCENE_ID: u32 = 0x7E_01D8;
/// The first scene a pack gives: 0 to 81 are the original's.
const FIRST_PACK_SCENE: u8 = 82;
/// `03:B4D3`: the `INC $01BB` of the command `join`, with the member's record in its party slot.
pub(super) const JOIN_KEY: u32 = 0x03_B4D3;
/// `00:8000`: the boot, which a reset and the Game Over screen go to.
pub(super) const BOOT_KEY: u32 = 0x00_8000;
/// `01:C671`: the game's add to the item list (M8; the id from `$1640`; an `RTL`).
const ADD_ITEM: u32 = 0x01_C671;
/// `03:B01B`: the first frame of the original's `battle`, after it has read its operands and moved its step on.
const BATTLE_START: u32 = 0x03_B01B;
/// `03:B02A`: the later frames of the original's `battle`: the won label, or past it.
const BATTLE_RESULT: u32 = 0x03_B02A;
/// `03:B3BD`: the handler of `camera2`: the walking figure's set-up, the camera's follow in the moving step, and the
/// step's code by `scene_op_state`.
const FLIGHT: u32 = 0x03_B3BD;
/// The moving step of `camera2`, and the byte that lets the camera follow in it (bit 7 clear).
const FLIGHT_MOVING: u8 = 2;
const FLIGHT_FOLLOW: u32 = 0x7E_01DB;
/// The move in progress: the direction (0 down, 1 up, 2 left, 3 right), the pixels a frame (a word) and the frames left.
const MOVE_DIRECTION: u32 = 0x7E_164F;
const MOVE_SPEED: u32 = 0x7E_1650;
const MOVE_FRAMES: u32 = 0x7E_1652;
/// The pixels a frame of the original's flights.
const FLIGHT_SPEED: u16 = 4;
/// The leader's position (x, y words), and how far past `gomap`'s position it stands.
const LEADER: u32 = 0x7E_01A2;
const LEADER_PAST: (u16, u16) = (0x80, 0x78);
/// `03:AE5E`: the later frames of the original's `text`: the tail once the message is closed.
const MESSAGE_WAIT: u32 = 0x03_AE5E;
/// `scene_op_state` (`$01DA`): the step of a command that takes several frames.
const SCENE_OP_STATE: u32 = 0x7E_01DA;
/// `state_1648`: bit 7 while a scene is on.
const STATE_1648: u32 = 0x7E_1648;
/// The message in progress (`$071B`, bit 7), its number (`$072C`) and the word it is at (`$072A`).
const MESSAGE_STATE: u32 = 0x7E_071B;
const MESSAGE_NUMBER: u32 = 0x7E_072C;
const MESSAGE_WORD: u32 = 0x7E_072A;
/// The game's message "You can't carry any more.".
const CANNOT_CARRY: u8 = 0x53;
/// The item list (two bytes an entry), its count and the most entries it holds.
#[cfg(test)]
const ITEM_LIST: u32 = 0x7E_0100;
const ITEM_COUNT: u32 = 0x7E_01B2;
const ITEM_ENTRIES: u8 = 24;
/// Where `01:C671` takes the object's id from (`message_name_slots`).
const ITEM_ID_SLOT: u32 = 0x7E_1640;
/// `encounter_group_index` and the byte the `battle` command's second operand goes to.
const GROUP_INDEX: u32 = 0x7E_0EA3;
/// The original's battle commands, and the extension that leaves the enemies free to flee.
const BATTLE: u8 = 0x11;
const BATTLE_AGAIN: u8 = 0x30;
const BATTLE_FLEEABLE: u8 = 0x39;
/// Where a record keeps its unit id.
const UNIT_AT: u32 = 0x01;
/// The battle's flee byte, and the bit the story's fights set in it: no enemy runs away before the battle.
const FLEE_FLAGS: u32 = 0x7E_0EA2;
const NO_FLIGHT: u8 = 0x20;
const BATTLE_BACKGROUND: u32 = 0x7E_164B;
/// `battle_phase`, and its value when the battle goes on in the enemy's next form.
const BATTLE_PHASE: u32 = 0x7E_00AB;
const FORM_CHANGE: u8 = 0x16;
/// The nine party records of 32 bytes, the party's order (ids ended by `$FF`) and its count.
const PARTY: u32 = 0x7E_0B00;
const RECORD: usize = 0x20;
const PARTY_SLOTS: usize = state::PARTY_SLOTS as usize;
const PARTY_LEN: usize = RECORD * PARTY_SLOTS;
const PARTY_ORDER: u32 = 0x7E_0190;
const ORDER_LEN: usize = 16;
const PARTY_COUNT: u32 = 0x7E_01BB;
/// The roster: a record of 32 bytes per character id. Its bytes `+02` (the level) and `+1C` (the id) tell a member's.
const ROSTER: u32 = 0x7E_2800;
const LEVEL_AT: usize = 0x02;
const CHARACTER_AT: usize = 0x1C;
/// The flags of a record in use.
const IN_USE: u8 = 0xC0;
/// The wide BP parts of the party records, in the mod state block.
const PARTY_HIGH_AT: u32 = BLOCK + state::PARTY_HIGH as u32;
const PARTY_HIGH_LEN: usize = 2 * PARTY_SLOTS;
/// The party kept during a battle of chosen fighters: upper work RAM that no routine of the game writes, valid only
/// with the marker `SSDw`. After the marker, the parts of [`PARTS`] in order.
const KEPT: u32 = 0x7F_F800;
const KEPT_MARKER: [u8; 4] = *b"SSDw";
/// What is kept: each part's address and length.
const PARTS: [(u32, usize); 4] = [
    (PARTY, PARTY_LEN),
    (PARTY_ORDER, ORDER_LEN),
    (PARTY_COUNT, 1),
    (PARTY_HIGH_AT, PARTY_HIGH_LEN),
];

/// Where the original goes on after an extension command's frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Then {
    /// The command is over: the commands' tail.
    Tail,
    /// The first frame of the original's battle.
    StartBattle,
    /// A later frame of the original's battle.
    BattleResult,
    /// The game's add of an object, which returns to the tail.
    AddItem,
    /// A later frame of the original's `text`.
    AwaitMessage,
    /// A moving frame of the original's `camera2`.
    Fly,
    /// The boot, for the title.
    Title,
    /// The dispatch again, for the command now in `scene_op`.
    Dispatch,
}

/// The bus a command runs on: the game's memory as the CPU sees it. A test runs the commands on a map instead.
pub(super) trait Bus {
    fn read(&self, address: u32) -> u8;
    fn write(&mut self, address: u32, value: u8);
}

/// The bus of a wrapper: the reads and writes of the routine's context.
pub(super) struct Cpu<'c, 'a>(pub(super) &'c mut Ctx<'a>);

impl Bus for Cpu<'_, '_> {
    fn read(&self, address: u32) -> u8 {
        self.0.peek8(address)
    }

    fn write(&mut self, address: u32, value: u8) {
        self.0.write8(address, value);
    }
}

/// The 24-bit script pointer: the word at `$A5` and the bank at `$A7`.
fn pointer(bus: &impl Bus) -> u32 {
    u32::from(bus.read(POINTER))
        | u32::from(bus.read(POINTER + 1)) << 8
        | u32::from(bus.read(POINTER + 2)) << 16
}

/// `scene_offset`: the position of the next byte of the script.
fn offset(bus: &impl Bus) -> u16 {
    u16::from_le_bytes([bus.read(SCENE_OFFSET), bus.read(SCENE_OFFSET + 1)])
}

fn set_offset(bus: &mut impl Bus, value: u16) {
    let [low, high] = value.to_le_bytes();
    bus.write(SCENE_OFFSET, low);
    bus.write(SCENE_OFFSET + 1, high);
}

/// The word at script position `at`, read as the engine reads an operand: the byte at `pointer + at` (24-bit, so a
/// carry goes into the bank), then the byte after it.
fn operand(bus: &impl Bus, pointer: u32, at: u16) -> u16 {
    let byte = |k: u32| bus.read((pointer + u32::from(at) + k) & 0xFF_FFFF);
    u16::from(byte(0)) | u16::from(byte(1)) << 8
}

/// Whether the marker of the extended flags is in place.
pub(super) fn marked(bus: &impl Bus) -> bool {
    MARKER.iter().enumerate().all(|(k, &byte)| bus.read(FLAG_MARKER + k as u32) == byte)
}

/// The byte and the bit of extended flag `flag`, `None` past the bank.
fn bit(flag: u16) -> Option<(u32, u8)> {
    (flag < FLAG_COUNT).then(|| (FLAGS + u32::from(flag / 8), 1 << (flag % 8)))
}

/// Whether extended flag `flag` is set (clear without the marker).
pub(super) fn is_set(bus: &impl Bus, flag: u16) -> bool {
    match bit(flag) {
        Some((address, mask)) if marked(bus) => bus.read(address) & mask != 0,
        _ => false,
    }
}

/// Writes the marker, after clearing the 256 bytes of the flags and the spare bytes before the marker (`$7F:FCF8-FCFB`,
/// where the trigger dispatch keeps its state, `mods::triggers`). Without the marker every flag reads clear, so the clearing
/// changes no flag.
pub(super) fn mark(bus: &mut impl Bus) {
    for k in 0..256 {
        bus.write(FLAGS + k, 0);
    }
    for k in 0..SPARE_LEN {
        bus.write(SPARE + k, 0);
    }
    for (k, &byte) in MARKER.iter().enumerate() {
        bus.write(FLAG_MARKER + k as u32, byte);
    }
}

/// Sets extended flag `flag`; without the marker, first marks the bank (see [`mark`]).
fn set(bus: &mut impl Bus, flag: u16) {
    let Some((address, mask)) = bit(flag) else { return };
    if !marked(bus) {
        mark(bus);
    }
    let value = bus.read(address) | mask;
    bus.write(address, value);
}

/// Clears extended flag `flag`, when the bank is marked (without the marker every flag is clear already).
fn clear(bus: &mut impl Bus, flag: u16) {
    let Some((address, mask)) = bit(flag) else { return };
    if marked(bus) {
        let value = bus.read(address) & !mask;
        bus.write(address, value);
    }
}

fn read_bytes<const N: usize>(bus: &impl Bus, address: u32) -> [u8; N] {
    std::array::from_fn(|k| bus.read(address + k as u32))
}

fn write_bytes(bus: &mut impl Bus, address: u32, bytes: &[u8]) {
    for (k, &byte) in bytes.iter().enumerate() {
        bus.write(address + k as u32, byte);
    }
}

/// Whether a party is kept.
fn kept(bus: &impl Bus) -> bool {
    read_bytes::<4>(bus, KEPT) == KEPT_MARKER
}

/// Keeps the party (see [`PARTS`]).
fn keep(bus: &mut impl Bus) {
    let mut to = KEPT + 4;
    for (from, len) in PARTS {
        for k in 0..len as u32 {
            let byte = bus.read(from + k);
            bus.write(to + k, byte);
        }
        to += len as u32;
    }
    write_bytes(bus, KEPT, &KEPT_MARKER);
}

/// The record in party slot `slot` and the wide part of its BP.
fn slot_record(bus: &impl Bus, slot: u32) -> ([u8; RECORD], [u8; 2]) {
    (read_bytes(bus, PARTY + RECORD as u32 * slot), read_bytes(bus, PARTY_HIGH_AT + 2 * slot))
}

/// The first party slot whose record is `character`'s and in use.
fn party_slot(bus: &impl Bus, character: u8) -> Option<u32> {
    (0..PARTY_SLOTS as u32).find(|&slot| {
        let (record, _) = slot_record(bus, slot);
        record[0] >= IN_USE && record[CHARACTER_AT] == character
    })
}

/// Where the wide part of `character`'s BP snapshot is, when the mod state block is live and has one for it. It is
/// where a character who is not in the party has its wide BP.
fn snapshot_part(bus: &impl Bus, character: u8) -> Option<u32> {
    (read_bytes::<4>(bus, state::MARKER_AT) == state::MARKER)
        .then(|| state::snapshot_high(character))
        .flatten()
        .map(|at| BLOCK + at as u32)
}

/// The record of `character` as the party holds it, with the wide part of its slot's BP; else the roster's, in use,
/// with its snapshot's wide part, when it is that character's (a level of 0 is a slot the game never filled).
fn fighter(bus: &impl Bus, character: u8) -> Option<([u8; RECORD], [u8; 2])> {
    if let Some(slot) = party_slot(bus, character) {
        return Some(slot_record(bus, slot));
    }
    let mut record: [u8; RECORD] = read_bytes(bus, ROSTER + RECORD as u32 * u32::from(character));
    (record[CHARACTER_AT] == character && record[LEVEL_AT] != 0).then(|| {
        record[0] = IN_USE;
        let high = snapshot_part(bus, character).map_or([0, 0], |at| read_bytes(bus, at));
        (record, high)
    })
}

/// Puts back a fighter's record and wide part as the battle leaves them, after the kept party is back: in the party
/// slot of its character, else in the roster, which keeps its own flags, and in the snapshot's wide part.
fn put_back(bus: &mut impl Bus, mut record: [u8; RECORD], high: [u8; 2]) {
    let character = record[CHARACTER_AT];
    if let Some(slot) = party_slot(bus, character) {
        write_bytes(bus, PARTY + RECORD as u32 * slot, &record);
        write_bytes(bus, PARTY_HIGH_AT + 2 * slot, &high);
        return;
    }
    let roster = ROSTER + RECORD as u32 * u32::from(character);
    record[0] = bus.read(roster);
    write_bytes(bus, roster, &record);
    if let Some(at) = snapshot_part(bus, character) {
        write_bytes(bus, at, &high);
    }
}

/// Makes the party the `characters` that have a record, in their order, after keeping it. `false`, with nothing
/// written, when none of them has one.
fn choose(bus: &mut impl Bus, characters: &[u8]) -> bool {
    let fighters: Vec<(u8, [u8; RECORD], [u8; 2])> = characters
        .iter()
        .filter_map(|&id| fighter(bus, id).map(|(record, high)| (id, record, high)))
        .take(PARTY_SLOTS)
        .collect();
    if fighters.is_empty() {
        return false;
    }
    keep(bus);
    for slot in 0..PARTY_SLOTS {
        let (record, high) =
            fighters.get(slot).map_or(([0; RECORD], [0; 2]), |&(_, record, high)| (record, high));
        write_bytes(bus, PARTY + (RECORD * slot) as u32, &record);
        write_bytes(bus, PARTY_HIGH_AT + 2 * slot as u32, &high);
    }
    for slot in 0..fighters.len() as u32 {
        // Full HP and KI: the maxima (`+0A`, `+0C`) over the current ones (`+03`, `+05`).
        let record = PARTY + RECORD as u32 * slot;
        let maxima: [u8; 4] = read_bytes(bus, record + 0x0A);
        write_bytes(bus, record + 0x03, &maxima);
    }
    for (at, &(id, ..)) in fighters.iter().enumerate() {
        bus.write(PARTY_ORDER + at as u32, id);
    }
    bus.write(PARTY_ORDER + fighters.len() as u32, 0xFF);
    bus.write(PARTY_COUNT, fighters.len() as u8);
    true
}

/// The party list rebuilt from the records as `03:E4D1` does: the character of each record in use, in the order of the
/// slots, then `$FF`.
fn rebuild_order(bus: &mut impl Bus) {
    let mut len = 0;
    for slot in 0..PARTY_SLOTS as u32 {
        let (record, _) = slot_record(bus, slot);
        if record[0] >= IN_USE {
            bus.write(PARTY_ORDER + len, record[CHARACTER_AT]);
            len += 1;
        }
    }
    bus.write(PARTY_ORDER + len, 0xFF);
}

/// A `join` of scene `scene` has put its record in party slot `slot`: in a pack's scene the slot takes the high part of
/// the character's BP, and the list is rebuilt.
fn after_join(bus: &mut impl Bus, scene: u8, slot: u32) {
    if scene < FIRST_PACK_SCENE || slot >= PARTY_SLOTS as u32 {
        return;
    }
    let (record, _) = slot_record(bus, slot);
    if let Some(at) = snapshot_part(bus, record[CHARACTER_AT]) {
        let high: [u8; 2] = read_bytes(bus, at);
        write_bytes(bus, PARTY_HIGH_AT + 2 * slot, &high);
    }
    rebuild_order(bus);
}

/// [`JOIN_KEY`] (see the module documentation).
pub(super) fn join_wrapper(ctx: &mut Ctx<'_>) {
    let scene = ctx.peek8(SCENE_ID);
    // `Y` is the record's offset: the copy keeps it.
    let slot = u32::from(ctx.y()) / RECORD as u32;
    after_join(&mut Cpu(&mut *ctx), scene, slot);
    ctx.resume_at(JOIN_KEY);
}

/// The end of a battle: the kept party comes back, if a party is kept and the battle is over, with the fighters'
/// records as they are now.
fn after_battle(bus: &mut impl Bus) {
    if !kept(bus) || bus.read(BATTLE_PHASE) == FORM_CHANGE {
        return;
    }
    let fighters: Vec<_> = (0..PARTY_SLOTS as u32)
        .map(|slot| slot_record(bus, slot))
        .filter(|(record, _)| record[0] != 0)
        .collect();
    let mut from = KEPT + 4;
    for (to, len) in PARTS {
        for k in 0..len as u32 {
            let byte = bus.read(from + k);
            bus.write(to + k, byte);
        }
        from += len as u32;
    }
    for (record, high) in fighters {
        put_back(bus, record, high);
    }
    forget_battle(bus);
}

/// Forgets the kept party, when there is one.
fn forget_battle(bus: &mut impl Bus) {
    if kept(bus) {
        write_bytes(bus, KEPT, &[0; 4]);
    }
}

/// The first frame of `battle.with` (see the module documentation).
fn battle_with(bus: &mut impl Bus, pointer: u32, mut at: u16) -> Then {
    let mut characters = Vec::new();
    // One past the nine a list holds, so that the end byte of a full list is read too.
    for _ in 0..=PARTY_SLOTS {
        let id = operand(bus, pointer, at).to_le_bytes()[0];
        at += 1;
        if id == ssd_mod::scene::ops::CHARACTERS_END {
            break;
        }
        characters.push(id);
    }
    let group = operand(bus, pointer, at).to_le_bytes()[0];
    at += 1;
    if !choose(bus, &characters) {
        set_offset(bus, at + 2);
        return Then::Tail;
    }
    set_offset(bus, at);
    // As the scenes' effect does before a story fight (`03:BA71`); the scene's `end` clears the byte.
    let flee = bus.read(FLEE_FLAGS);
    bus.write(FLEE_FLAGS, flee | NO_FLIGHT);
    bus.write(GROUP_INDEX, group);
    bus.write(SCENE_OP_STATE, 1);
    Then::StartBattle
}

/// The first frame of `item.give` (see the module documentation).
fn item_give(bus: &mut impl Bus, pointer: u32, at: u16) -> Then {
    let object = operand(bus, pointer, at).to_le_bytes()[0];
    set_offset(bus, at + 1);
    if bus.read(ITEM_COUNT) < ITEM_ENTRIES {
        bus.write(ITEM_ID_SLOT, object);
        return Then::AddItem;
    }
    // As `00:89AC` starts a message.
    write_bytes(bus, MESSAGE_NUMBER, &[CANNOT_CARRY, 0]);
    bus.write(MESSAGE_STATE, 0x80);
    bus.write(MESSAGE_WORD, 0);
    bus.write(SCENE_OP_STATE, 1);
    Then::AwaitMessage
}

/// The direction and the pixels of the next step of a flight from `leader` to `target`, `None` once it is there.
fn flight_step(leader: (u16, u16), target: (u16, u16)) -> Option<(u8, u16)> {
    let step = |from: u16, to: u16, back: u8, on: u8| {
        let direction = if to < from { back } else { on };
        (from != to).then(|| (direction, from.abs_diff(to).min(FLIGHT_SPEED)))
    };
    step(leader.0, target.0, 2, 3).or_else(|| step(leader.1, target.1, 1, 0))
}

/// A frame of `fly.to` (see the module documentation).
fn fly_to(bus: &mut impl Bus, pointer: u32, at: u16) -> Then {
    let target = (
        operand(bus, pointer, at).wrapping_add(LEADER_PAST.0),
        operand(bus, pointer, at + 2).wrapping_add(LEADER_PAST.1),
    );
    let leader = |k| u16::from_le_bytes(read_bytes(bus, LEADER + k));
    let Some((direction, pixels)) = flight_step((leader(0), leader(2)), target) else {
        set_offset(bus, at + 4);
        return Then::Tail;
    };
    bus.write(MOVE_DIRECTION, direction);
    write_bytes(bus, MOVE_SPEED, &pixels.to_le_bytes());
    // Two: the moving step counts one off, and ends the move only at zero.
    bus.write(MOVE_FRAMES, 2);
    bus.write(FLIGHT_FOLLOW, 0);
    bus.write(SCENE_OP_STATE, FLIGHT_MOVING);
    Then::Fly
}

/// Before an original command `code` of scene `scene` runs: on the first frame of a battle of a pack's scene, no enemy
/// flees it.
fn before_original(bus: &mut impl Bus, scene: u8, code: u8) {
    if scene >= FIRST_PACK_SCENE
        && matches!(code, BATTLE | BATTLE_AGAIN)
        && bus.read(SCENE_OP_STATE) == 0
    {
        let flee = bus.read(FLEE_FLAGS);
        bus.write(FLEE_FLAGS, flee | NO_FLIGHT);
    }
}

/// Runs a frame of the extension command `code` for the scene in progress: on its first frame its operands are read at
/// the script's offset, the offset moves past what is read, and the command acts (see the module documentation).
fn run(bus: &mut impl Bus, code: u8) -> Then {
    let first = bus.read(SCENE_OP_STATE) == 0;
    match code {
        0x36 if !first => {
            // The scene goes on, so the battle is over: the party is back even when its end was not passed.
            after_battle(bus);
            return Then::BattleResult;
        }
        0x37 if !first => return Then::AwaitMessage,
        BATTLE_FLEEABLE => {
            // The original's `battle` from here: it reads the operands, and its later frames are dispatched as its own,
            // past their first one, where the bit would be set.
            let flee = bus.read(FLEE_FLAGS);
            bus.write(FLEE_FLAGS, flee & !NO_FLIGHT);
            bus.write(SCENE_OP, BATTLE);
            return Then::Dispatch;
        }
        _ => {}
    }
    let pointer = pointer(bus);
    let at = offset(bus);
    match code {
        0x33 => {
            let flag = operand(bus, pointer, at);
            set(bus, flag);
            set_offset(bus, at + 2);
        }
        0x34 => {
            let flag = operand(bus, pointer, at);
            clear(bus, flag);
            set_offset(bus, at + 2);
        }
        0x35 => {
            let flag = operand(bus, pointer, at);
            if is_set(bus, flag) {
                // As `ifflag` does: the label is an address in the script's bank, the offset is from the pointer's low word.
                let label = operand(bus, pointer, at + 2);
                set_offset(bus, label.wrapping_sub((pointer & 0xFFFF) as u16));
            } else {
                set_offset(bus, at + 4);
            }
        }
        0x36 => return battle_with(bus, pointer, at),
        0x3B => return fly_to(bus, pointer, at),
        0x37 => return item_give(bus, pointer, at),
        0x3A => {
            let [character, unit] = operand(bus, pointer, at).to_le_bytes();
            set_offset(bus, at + 2);
            if let Some(slot) = party_slot(bus, character) {
                bus.write(PARTY + RECORD as u32 * slot + UNIT_AT, unit);
            }
        }
        0x38 => {
            super::chapter::mark_end(bus);
            for address in [MESSAGE_STATE, STATE_1648, SCENE_OP] {
                bus.write(address, 0);
            }
            return Then::Title;
        }
        _ => {}
    }
    Then::Tail
}

/// `03:AC41`: the extension commands run here; every other command is the original's, which runs when this declines.
pub(super) fn scene_ext_wrapper(ctx: &mut Ctx<'_>) {
    let code = ctx.peek8(SCENE_OP);
    if code < FIRST {
        let scene = ctx.peek8(SCENE_ID);
        before_original(&mut Cpu(&mut *ctx), scene, code);
        ctx.resume_at(DISPATCH_KEY);
        return;
    }
    let next = match run(&mut Cpu(&mut *ctx), code) {
        Then::Tail => TAIL,
        Then::StartBattle => {
            // `battle.with` names no background: its battle is fought before the one of the map the party is on.
            let background = super::maps::battle_background(ctx);
            ctx.write8(BATTLE_BACKGROUND, background);
            BATTLE_START
        }
        Then::BattleResult => BATTLE_RESULT,
        Then::AwaitMessage => MESSAGE_WAIT,
        Then::Fly => FLIGHT,
        Then::Title => BOOT_KEY,
        Then::Dispatch => DISPATCH_KEY,
        Then::AddItem => {
            push_return(ctx, TAIL);
            ADD_ITEM
        }
    };
    ctx.resume_at(next);
}

/// Pushes what a `JSL` pushes for its routine's `RTL` to go on at `to`: the bank, then the address before `to`, high
/// byte first.
fn push_return(ctx: &mut Ctx<'_>, to: u32) {
    let mut registers = ctx.registers();
    let back = to - 1;
    for byte in [(back >> 16) as u8, (back >> 8) as u8, back as u8] {
        ctx.write8(0x7E_0000 | u32::from(registers.s), byte);
        registers.s = registers.s.wrapping_sub(1);
    }
    ctx.set_registers(registers);
}

/// `05:97EA`: the end of a battle (see [`after_battle`]).
pub(super) fn battle_end_wrapper(ctx: &mut Ctx<'_>) {
    after_battle(&mut Cpu(&mut *ctx));
    ctx.resume_at(BATTLE_END_KEY);
}

/// Where a battle's table of scene routines goes on for the scene in progress: `own` (the original's own load of the
/// id) for a scene the table has, else `past`.
fn scene_routine(id: u8, own: u32, past: u32) -> u32 {
    if id < SCENE_ROUTINES { own } else { past }
}

/// `03:D4C5` (see the module documentation).
pub(super) fn scene_start_wrapper(ctx: &mut Ctx<'_>) {
    let id = ctx.peek8(SCENE_ID);
    ctx.resume_at(scene_routine(id, SCENE_START_KEY, SCENE_START_NONE));
}

/// `03:DAAA` (see the module documentation).
pub(super) fn scene_message_wrapper(ctx: &mut Ctx<'_>) {
    let id = ctx.peek8(SCENE_ID);
    ctx.resume_at(scene_routine(id, SCENE_MESSAGE_KEY, SCENE_MESSAGE_USUAL));
}

/// `00:8000`: the boot forgets a battle of chosen fighters a reset left open.
pub(super) fn boot_wrapper(ctx: &mut Ctx<'_>) {
    forget_battle(&mut Cpu(&mut *ctx));
    ctx.resume_at(BOOT_KEY);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::ops::RangeInclusive;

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

    /// A memory with the script `bytes` at bank address `pointer` and the offset `offset`.
    fn script(bytes: &[u8], pointer: u32, offset: u16) -> Memory {
        let mut memory = Memory::default();
        for (k, &byte) in pointer.to_le_bytes()[..3].iter().enumerate() {
            memory.write(POINTER + k as u32, byte);
        }
        set_offset(&mut memory, offset);
        for (k, &byte) in bytes.iter().enumerate() {
            memory.write(pointer + k as u32, byte);
        }
        memory
    }

    #[test]
    fn an_operand_is_read_where_the_engine_reads_it_even_across_the_bank() {
        let memory = script(&[0x20, 0x41], 0x06_8000, 0);
        assert_eq!(operand(&memory, 0x06_8000, 0), 0x4120);
        let mut across = Memory::default();
        across.write(0x07_0000, 0xAB);
        across.write(0x07_0001, 0xCD);
        assert_eq!(operand(&across, 0x06_FFFF, 1), 0xCDAB, "the carry goes into the bank");
    }

    #[test]
    fn flagx_set_and_clear_use_the_marker_and_the_bit_layout() {
        let mut memory = Memory::default();
        set(&mut memory, 1000);
        assert!(marked(&memory), "the marker is written");
        assert_eq!(memory.read(FLAGS + 125), 0x01, "flag 1000 is bit 0 of byte 125");
        assert!(is_set(&memory, 1000));
        assert!(!is_set(&memory, 999));
        clear(&mut memory, 1000);
        assert!(!is_set(&memory, 1000));
        assert!(marked(&memory), "a clear keeps the marker");
    }

    #[test]
    fn without_the_marker_every_flag_reads_clear_and_a_set_clears_the_bank_first() {
        let mut memory = Memory::default();
        for k in 0..256 {
            memory.write(FLAGS + k, 0xFF);
        }
        assert!(!is_set(&memory, 5), "no marker: clear");
        clear(&mut memory, 3);
        assert!(!marked(&memory), "a clear without the marker writes nothing");
        set(&mut memory, 5);
        assert!(marked(&memory));
        assert_eq!(
            memory.read(FLAGS),
            0x20,
            "the old bytes are cleared: flag 5 is bit 5 of byte 0"
        );
        assert_eq!(memory.read(FLAGS + 1), 0, "and the rest of the bank too");
        assert!(is_set(&memory, 5));
        assert!(!is_set(&memory, 6));
    }

    #[test]
    fn a_flag_past_the_bank_is_neither_set_nor_cleared_and_reads_clear() {
        let mut memory = Memory::default();
        set(&mut memory, FLAG_COUNT);
        assert!(!marked(&memory), "nothing is written past the bank");
        assert!(!is_set(&memory, FLAG_COUNT));
        set(&mut memory, 7);
        clear(&mut memory, FLAG_COUNT);
        assert!(is_set(&memory, 7), "the other flags are unchanged");
    }

    #[test]
    fn set_and_clear_move_past_their_operands_and_if_jumps_or_moves_past_its_four() {
        // The script at $06:8100: the opcode is at offset 0 and the offset is past it, at the operands.
        let mut memory = script(&[0x33, 0x05, 0x00], 0x06_8100, 1);
        run(&mut memory, 0x33);
        assert_eq!(offset(&memory), 3, "set moves past its two operand bytes");
        assert!(is_set(&memory, 5));
        let mut memory = script(&[0x34, 0x05, 0x00], 0x06_8100, 1);
        set(&mut memory, 5);
        run(&mut memory, 0x34);
        assert_eq!(offset(&memory), 3, "clear moves past its two operand bytes");
        assert!(!is_set(&memory, 5));

        // `flagx.if 5, $8120`: with flag 5 set the offset is the label minus the pointer's low word, $20 here.
        let bytes = [0x35, 0x05, 0x00, 0x20, 0x81];
        let mut memory = script(&bytes, 0x06_8100, 1);
        set(&mut memory, 5);
        run(&mut memory, 0x35);
        assert_eq!(offset(&memory), 0x20, "the label, as `ifflag` gives it");
        let mut memory = script(&bytes, 0x06_8100, 1);
        run(&mut memory, 0x35);
        assert_eq!(offset(&memory), 5, "flag clear: past the four operand bytes");
    }

    /// A party record in use of `character` at `level`, with a byte of its own (`+03`, the HP) to tell it by. Its
    /// maximum HP is 250 and its maximum KI 60.
    fn record(character: u8, level: u8, hp: u8) -> [u8; RECORD] {
        let mut bytes = [0_u8; RECORD];
        bytes[0] = 0xC0;
        bytes[2] = level;
        bytes[3] = hp;
        bytes[5] = 5;
        bytes[0x0A] = 250;
        bytes[0x0C] = 60;
        bytes[0x1C] = character;
        bytes
    }

    /// `record` as a chosen fighter enters the battle: with full HP and KI.
    fn rested(mut record: [u8; RECORD]) -> [u8; RECORD] {
        record.copy_within(0x0A..0x0C, 3);
        record.copy_within(0x0C..0x0E, 5);
        record
    }

    fn put(memory: &mut Memory, address: u32, bytes: &[u8]) {
        for (k, &byte) in bytes.iter().enumerate() {
            memory.write(address + k as u32, byte);
        }
    }

    fn get(memory: &Memory, address: u32, len: usize) -> Vec<u8> {
        (0..len as u32).map(|k| memory.read(address + k)).collect()
    }

    /// The script `battle.with 9 0, 112, $8140` at $06:8100, past its opcode; the party is characters 0, 1 and 2, the
    /// roster holds character 9, and the slots of characters 0 and 1 have wide BP parts of their own.
    fn fight() -> Memory {
        let mut memory = script(&[0x36, 9, 0, 0xFF, 112, 0x40, 0x81], 0x06_8100, 1);
        for (slot, character) in [0_u8, 1, 2].into_iter().enumerate() {
            put(&mut memory, PARTY + 0x20 * slot as u32, &record(character, 30, 100 + character));
        }
        put(&mut memory, ROSTER + 9 * 0x20, &record(9, 40, 199));
        // A roster record of the game's holds no flags for a member that is out of the party.
        memory.write(ROSTER + 9 * 0x20, 0);
        put(&mut memory, PARTY_ORDER, &[0, 1, 2, 0xFF]);
        memory.write(PARTY_COUNT, 3);
        put(&mut memory, PARTY_HIGH_AT, &[1, 0, 2, 0, 3, 0]);
        memory
    }

    /// The party as a save would keep it: the records, the order, the count and the wide parts.
    fn party(memory: &Memory) -> [Vec<u8>; 4] {
        [
            get(memory, PARTY, PARTY_LEN),
            get(memory, PARTY_ORDER, ORDER_LEN),
            get(memory, PARTY_COUNT, 1),
            get(memory, PARTY_HIGH_AT, PARTY_HIGH_LEN),
        ]
    }

    #[test]
    fn battle_with_makes_the_party_the_listed_characters_and_starts_the_group() {
        let mut memory = fight();
        assert_eq!(run(&mut memory, 0x36), Then::StartBattle);
        assert_eq!(
            get(&memory, PARTY, RECORD),
            rested(record(9, 40, 199)),
            "9 leads, from the roster"
        );
        assert_eq!(
            get(&memory, PARTY + 0x20, RECORD),
            rested(record(0, 30, 100)),
            "0 from the party"
        );
        assert_eq!(get(&memory, PARTY + 0x40, PARTY_LEN - 0x40), vec![0; PARTY_LEN - 0x40]);
        assert_eq!(get(&memory, PARTY_ORDER, 3), [9, 0, 0xFF]);
        assert_eq!(memory.read(PARTY_COUNT), 2);
        assert_eq!(get(&memory, PARTY_HIGH_AT, 4), [0, 0, 1, 0], "the wide part goes with 0");
        assert_eq!(memory.read(GROUP_INDEX), 112);
        assert_eq!(memory.read(SCENE_OP_STATE), 1);
        assert_eq!(offset(&memory), 5, "at the label, where the original's battle leaves it");
        // The next frames of the command are the original battle's.
        assert_eq!(run(&mut memory, 0x36), Then::BattleResult);
        assert_eq!(offset(&memory), 5);
    }

    #[test]
    fn a_chosen_fighter_enters_with_full_hp_and_ki() {
        let mut memory = fight();
        memory.write(PARTY + 3, 0);
        memory.write(PARTY + 5, 0);
        run(&mut memory, 0x36);
        assert_eq!(get(&memory, PARTY + 0x20 + 3, 4), [250, 0, 60, 0], "0 had no HP left");
        assert_eq!(get(&memory, PARTY + 3, 4), [250, 0, 60, 0], "9 too, from the roster");
    }

    /// The battle changes what it likes of the fighters' records: their HP, their level and their wide parts.
    fn play_and_end(memory: &mut Memory, hp: u8) {
        for slot in 0..2 {
            memory.write(PARTY + 0x20 * slot + 3, hp);
            memory.write(PARTY + 0x20 * slot + 2, 41);
        }
        put(memory, PARTY_HIGH_AT, &[8, 0, 9, 0]);
        after_battle(memory);
    }

    /// The party of [`fight`] after a battle in which 9 and 0 ended with `hp` at level 41: 0 keeps that in its own
    /// slot, with its wide part; 1 and 2, who did not fight, are as before.
    fn assert_party_after(memory: &Memory, before: &[Vec<u8>; 4], hp: u8) {
        let [records, order, count, high] = party(memory);
        let mut zero = rested(record(0, 30, 100));
        (zero[2], zero[3]) = (41, hp);
        assert_eq!(records[..RECORD], zero, "0 keeps what the battle gave it");
        assert_eq!(records[RECORD..], before[0][RECORD..], "1 and 2 as before, 9 not in the party");
        assert_eq!((&order, &count), (&before[1], &before[2]), "the order and the count");
        assert_eq!(high[..2], [9, 0], "0's wide part as the battle left it");
        assert_eq!(high[2..], before[3][2..]);
        // 9, who is not in the party, goes back to the roster, with the roster's flags.
        let nine = get(memory, ROSTER + 9 * 0x20, RECORD);
        assert_eq!(nine[..4], [0, 0, 41, hp]);
        assert_eq!(nine[0x1C], 9);
    }

    #[test]
    fn battle_with_restores_the_party_after_a_win() {
        let mut memory = fight();
        let before = party(&memory);
        run(&mut memory, 0x36);
        play_and_end(&mut memory, 7);
        assert_party_after(&memory, &before, 7);
        // Once only: a later battle's end changes nothing.
        memory.write(PARTY + 3, 55);
        after_battle(&mut memory);
        assert_eq!(memory.read(PARTY + 3), 55);
    }

    #[test]
    fn battle_with_restores_the_party_after_a_loss() {
        let mut memory = fight();
        let before = party(&memory);
        run(&mut memory, 0x36);
        // Every fighter falls: the end of the battle comes before the game chooses Game Over.
        play_and_end(&mut memory, 0);
        assert_party_after(&memory, &before, 0);
    }

    #[test]
    fn a_roster_fighter_keeps_the_wide_bp_of_its_snapshot() {
        let mut memory = fight();
        put(&mut memory, state::MARKER_AT, &state::MARKER);
        let snapshot = BLOCK + state::snapshot_high(9).unwrap() as u32;
        put(&mut memory, snapshot, &[7, 1]);
        run(&mut memory, 0x36);
        assert_eq!(get(&memory, PARTY_HIGH_AT, 2), [7, 1], "9 fights with its wide BP");
        after_battle(&mut memory);
        assert_eq!(get(&memory, snapshot, 2), [7, 1]);
        let mut memory = fight();
        put(&mut memory, state::MARKER_AT, &state::MARKER);
        run(&mut memory, 0x36);
        put(&mut memory, PARTY_HIGH_AT, &[2, 0]);
        after_battle(&mut memory);
        assert_eq!(get(&memory, snapshot, 2), [2, 0], "a BP that grew past 24 bits in the battle");
    }

    #[test]
    fn without_the_blocks_marker_a_roster_fighter_has_no_wide_bp() {
        let mut memory = fight();
        let snapshot = BLOCK + state::snapshot_high(9).unwrap() as u32;
        put(&mut memory, snapshot, &[0xEE, 0xEE]);
        run(&mut memory, 0x36);
        assert_eq!(get(&memory, PARTY_HIGH_AT, 2), [0, 0]);
        play_and_end(&mut memory, 7);
        assert_eq!(
            get(&memory, snapshot, 2),
            [0xEE, 0xEE],
            "nothing is written into a neutral block"
        );
    }

    #[test]
    fn no_one_flees_a_battle_of_chosen_fighters() {
        let mut memory = fight();
        memory.write(FLEE_FLAGS, 0x01);
        run(&mut memory, 0x36);
        assert_eq!(memory.read(FLEE_FLAGS), 0x21, "the story fights' flag, the other bits kept");
    }

    #[test]
    fn the_scenes_next_frame_puts_the_party_back_when_the_battles_end_did_not() {
        let mut memory = fight();
        let before = party(&memory);
        run(&mut memory, 0x36);
        // A battle left without its end: the scene goes on with the fighters still in the party.
        assert_eq!(run(&mut memory, 0x36), Then::BattleResult);
        assert_eq!(party(&memory)[1], before[1]);
        assert_eq!(party(&memory)[2], before[2]);
        assert!(!kept(&memory));
    }

    #[test]
    fn a_form_change_keeps_the_fighters_and_the_boot_forgets_a_battle_left_open() {
        let mut memory = fight();
        let before = party(&memory);
        run(&mut memory, 0x36);
        let fighters = party(&memory);
        memory.write(BATTLE_PHASE, FORM_CHANGE);
        after_battle(&mut memory);
        assert_eq!(party(&memory), fighters, "the battle goes on in the enemy's next form");
        // A reset in the battle: the next one must not take the old party.
        forget_battle(&mut memory);
        memory.write(BATTLE_PHASE, 0);
        after_battle(&mut memory);
        assert_ne!(party(&memory), before);
        assert_eq!(party(&memory), fighters);
    }

    #[test]
    fn without_a_battle_of_chosen_fighters_the_end_of_a_battle_and_the_boot_write_nothing() {
        let mut memory = Memory::default();
        after_battle(&mut memory);
        forget_battle(&mut memory);
        assert!(memory.0.is_empty(), "{:?}", memory.0);
    }

    #[test]
    fn battle_with_takes_the_characters_it_has_and_without_any_it_goes_on_past_its_label() {
        let mut memory = script(&[0x36, 10, 0, 0xFF, 112, 0x40, 0x81], 0x06_8100, 1);
        put(&mut memory, PARTY, &record(0, 30, 100));
        assert_eq!(run(&mut memory, 0x36), Then::StartBattle);
        assert_eq!(get(&memory, PARTY_ORDER, 2), [0, 0xFF], "10 has no record: it is left out");
        let mut memory = script(&[0x36, 10, 0xFF, 112, 0x40, 0x81], 0x06_8100, 1);
        put(&mut memory, PARTY, &record(0, 30, 100));
        let before = party(&memory);
        assert_eq!(run(&mut memory, 0x36), Then::Tail);
        assert_eq!(offset(&memory), 6, "as a battle that was not won");
        assert_eq!(party(&memory), before);
    }

    #[test]
    fn item_give_adds_with_the_games_routine_when_the_list_has_room() {
        let mut memory = script(&[0x37, 40], 0x06_8100, 1);
        memory.write(ITEM_COUNT, ITEM_ENTRIES - 1);
        assert_eq!(run(&mut memory, 0x37), Then::AddItem);
        assert_eq!(memory.read(ITEM_ID_SLOT), 40);
        assert_eq!(offset(&memory), 2);
    }

    #[test]
    fn item_give_with_a_full_list_gives_nothing() {
        let mut memory = script(&[0x37, 40], 0x06_8100, 1);
        memory.write(ITEM_COUNT, ITEM_ENTRIES);
        let list: Vec<u8> = (0..48).collect();
        put(&mut memory, ITEM_LIST, &list);
        assert_eq!(run(&mut memory, 0x37), Then::AwaitMessage);
        assert_eq!(memory.read(ITEM_COUNT), 24);
        assert_eq!(get(&memory, ITEM_LIST, 50), [list, vec![0, 0]].concat(), "no entry lost");
        // The game's "You can't carry any more." is up.
        assert_eq!(get(&memory, MESSAGE_NUMBER, 2), [CANNOT_CARRY, 0]);
        assert_eq!(memory.read(MESSAGE_STATE), 0x80);
        assert_eq!(memory.read(SCENE_OP_STATE), 1);
        assert_eq!(offset(&memory), 2);
        assert_eq!(run(&mut memory, 0x37), Then::AwaitMessage, "until it is closed");
        assert_eq!(offset(&memory), 2);
    }

    #[test]
    fn chapter_end_raises_the_event() {
        let mut memory = script(&[0x38], 0x06_8100, 1);
        memory.write(STATE_1648, 0x80);
        memory.write(SCENE_OP, 0x38);
        memory.write(MESSAGE_STATE, 0x80);
        assert_eq!(run(&mut memory, 0x38), Then::Title);
        assert_eq!(
            [memory.read(STATE_1648), memory.read(SCENE_OP), memory.read(MESSAGE_STATE)],
            [0, 0, 0],
            "no scene and no message is left, as the Game Over screen leaves them"
        );
        let mut wram = vec![0_u8; 0x2_0000];
        for (&address, &byte) in &memory.0 {
            if address >= 0x7E_0000 {
                wram[(address - 0x7E_0000) as usize] = byte;
            }
        }
        let events = crate::mods::chapter::chapter_end_events(&wram);
        assert!(
            events.iter().any(|event| matches!(
                event,
                ssd_oracle::HostEvent::App { tag, .. } if *tag == crate::mods::chapter::CHAPTER_END_TAG
            )),
            "{events:?}"
        );
    }

    #[test]
    fn no_enemy_flees_a_battle_of_a_packs_scene() {
        for code in [BATTLE, BATTLE_AGAIN] {
            let mut memory = Memory::default();
            before_original(&mut memory, FIRST_PACK_SCENE - 1, code);
            assert_eq!(memory.read(FLEE_FLAGS), 0, "an original scene is the original's");
            put(&mut memory, FLEE_FLAGS, &[0x01]);
            before_original(&mut memory, FIRST_PACK_SCENE, code);
            assert_eq!(memory.read(FLEE_FLAGS), 0x01 | NO_FLIGHT);
        }
        // Another command, and a later frame of a battle, set nothing.
        let mut memory = Memory::default();
        before_original(&mut memory, FIRST_PACK_SCENE, 0x05);
        put(&mut memory, SCENE_OP_STATE, &[1]);
        before_original(&mut memory, FIRST_PACK_SCENE, BATTLE);
        assert_eq!(memory.read(FLEE_FLAGS), 0);
    }

    #[test]
    fn fly_to_steps_along_x_then_y_and_goes_past_its_operands_once_there() {
        // To the place of `gomap` 1280, 1672: the leader ends at (1408, 1792).
        let mut memory = script(&[0x3B, 0x00, 0x05, 0x88, 0x06], 0x82_9000, 1);
        let place = |memory: &mut Memory, x: u16, y: u16| {
            write_bytes(memory, LEADER, &x.to_le_bytes());
            write_bytes(memory, LEADER + 2, &y.to_le_bytes());
        };
        for (leader, direction, pixels) in
            [((1024, 512), 3, 4), ((1410, 512), 2, 2), ((1408, 512), 0, 4), ((1408, 1795), 1, 3)]
        {
            place(&mut memory, leader.0, leader.1);
            assert_eq!(run(&mut memory, 0x3B), Then::Fly, "{leader:?}");
            assert_eq!(
                (memory.read(MOVE_DIRECTION), memory.read(MOVE_SPEED), memory.read(MOVE_FRAMES)),
                (direction, pixels, 2),
                "{leader:?}"
            );
            assert_eq!((memory.read(SCENE_OP_STATE), offset(&memory)), (FLIGHT_MOVING, 1));
        }
        place(&mut memory, 1408, 1792);
        assert_eq!(run(&mut memory, 0x3B), Then::Tail);
        assert_eq!(offset(&memory), 5);
    }

    #[test]
    fn unit_set_finds_the_character_in_whatever_slot() {
        // `unit.set 0, $3B` at offset 1, with the character in the third slot.
        let mut memory = script(&[0x3A, 0, 0x3B], 0x82_9000, 1);
        put(&mut memory, PARTY, &record(2, 20, 10));
        put(&mut memory, PARTY + 0x40, &record(0, 20, 10));
        assert_eq!(run(&mut memory, 0x3A), Then::Tail);
        assert_eq!((memory.read(PARTY + 0x41), offset(&memory)), (0x3B, 3));
        // A character who is not in the party: nothing is written, and the script goes on.
        let mut memory = script(&[0x3A, 7, 0x3B], 0x82_9000, 1);
        put(&mut memory, PARTY, &record(2, 20, 10));
        let before = get(&memory, PARTY, PARTY_LEN);
        assert_eq!(run(&mut memory, 0x3A), Then::Tail);
        assert_eq!((get(&memory, PARTY, PARTY_LEN), offset(&memory)), (before, 3));
    }

    #[test]
    fn a_fleeable_battle_goes_on_as_the_originals_with_the_flight_free() {
        let mut memory = Memory::default();
        put(&mut memory, FLEE_FLAGS, &[NO_FLIGHT]);
        put(&mut memory, SCENE_OP, &[BATTLE_FLEEABLE]);
        assert_eq!(run(&mut memory, BATTLE_FLEEABLE), Then::Dispatch);
        assert_eq!((memory.read(SCENE_OP), memory.read(FLEE_FLAGS)), (BATTLE, 0));
    }

    #[test]
    fn a_join_in_a_pack_scene_puts_the_member_in_the_party_list() {
        let mut memory = Memory::default();
        put(&mut memory, PARTY, &record(0, 20, 10));
        put(&mut memory, PARTY + 0x20, &record(1, 18, 10));
        // A slot left free and the one the command filled.
        put(&mut memory, PARTY + 0x60, &record(9, 48, 10));
        put(&mut memory, PARTY_ORDER, &[0, 1, 0xFF]);
        after_join(&mut memory, FIRST_PACK_SCENE - 1, 3);
        assert_eq!(
            get(&memory, PARTY_ORDER, 3),
            [0, 1, 0xFF],
            "the original's scenes keep the original's way"
        );
        after_join(&mut memory, FIRST_PACK_SCENE, 3);
        assert_eq!(get(&memory, PARTY_ORDER, 4), [0, 1, 9, 0xFF]);
        assert_eq!(get(&memory, PARTY_HIGH_AT + 6, 2), [0, 0], "no block, no high part");
        // With the block live, the slot takes the high part of the character's snapshot.
        put(&mut memory, state::MARKER_AT, &state::MARKER);
        put(&mut memory, BLOCK + state::snapshot_high(9).unwrap() as u32, &[2, 0]);
        after_join(&mut memory, FIRST_PACK_SCENE, 3);
        assert_eq!(get(&memory, PARTY_HIGH_AT + 6, 2), [2, 0]);
    }

    #[test]
    fn a_pack_scene_takes_no_routine_from_a_battles_tables() {
        for id in [0, 0x35, 79] {
            assert_eq!(scene_routine(id, SCENE_START_KEY, SCENE_START_NONE), SCENE_START_KEY);
        }
        for id in [80, 82, 255] {
            assert_eq!(scene_routine(id, SCENE_START_KEY, SCENE_START_NONE), 0x03_D4C4);
            assert_eq!(scene_routine(id, SCENE_MESSAGE_KEY, SCENE_MESSAGE_USUAL), 0x03_DB50);
        }
    }

    #[test]
    fn the_addresses_are_the_documented_ones() {
        assert_eq!([SCENE_START_KEY, SCENE_MESSAGE_KEY], [0x03_D4C5, 0x03_DAAA]);
        assert_eq!(
            [BATTLE_END_KEY, BOOT_KEY, ADD_ITEM, BATTLE_START, BATTLE_RESULT, MESSAGE_WAIT],
            [0x05_97EA, 0x00_8000, 0x01_C671, 0x03_B01B, 0x03_B02A, 0x03_AE5E]
        );
        assert_eq!(DISPATCH_KEY, 0x03_AC41);
        assert_eq!(JOIN_KEY, 0x03_B4D3);
        assert_eq!(TAIL, 0x03_ACD7);
        assert_eq!(FLAG_MARKER, 0x7F_FCFC);
        assert_eq!(FLAGS, 0x7F_FD00);
    }

    /// The work-RAM index of `$7F:0000` (the index of `$7E:0000` is 0).
    const BANK_7F: usize = 0x1_0000;
    /// The extended flags' bytes, `$7F:FCFC` to `$7F:FDFF`, and the cheat block's upper range, `$7F:F001` to `$7F:FFFF`.
    const FLAG_RANGE: RangeInclusive<usize> = (BANK_7F + 0xFCFC)..=(BANK_7F + 0xFDFF);
    const UPPER_RANGE: RangeInclusive<usize> = (BANK_7F + 0xF001)..=(BANK_7F + 0xFFFF);
    /// The mod state block, `$7F:FAFC` to `$7F:FBFF` (its marker and its high parts: `mods::state`).
    const MOD_RANGE: RangeInclusive<usize> = (BANK_7F + 0xFAFC)..=(BANK_7F + 0xFBFF);

    /// What one replay wrote into a range of work RAM: the CPU's writes to it, the `WMDATA` writes to it (`$2180`,
    /// at the address `WMADD` holds), and the frames at whose end it differed from the frame before.
    #[derive(Debug, Default, PartialEq, Eq)]
    struct Writes {
        cpu: usize,
        wmdata: usize,
        frames: usize,
    }

    /// Plays `replay` on the ROM and counts, for each range, what it wrote there, and every `WMDATA` write.
    fn scan(
        rom: &[u8],
        replay: &ssd_oracle::Replay,
        ranges: &[RangeInclusive<usize>],
    ) -> (Vec<Writes>, usize) {
        let mut machine = replay.power_on(rom.to_vec()).expect("the replay powers on");
        machine.set_cpu_write_log(true);
        let stops = ssd_oracle::Stops { frame_end: true, ..ssd_oracle::Stops::default() };
        let mut before: Vec<Vec<u8>> =
            ranges.iter().map(|range| machine.wram()[range.clone()].to_vec()).collect();
        let mut written: Vec<Writes> = ranges.iter().map(|_| Writes::default()).collect();
        let (mut wmadd, mut wmdata_total) = (0_usize, 0_usize);
        while machine.frame_count() < replay.frames() {
            machine
                .run(&stops, &mut |f| replay.input(f), &mut ssd_oracle::NullAudio, u64::MAX)
                .expect("the replay runs");
            for (address, value) in machine.take_cpu_writes() {
                let (bank, offset) = ((address >> 16) & 0xFF, (address & 0xFFFF) as usize);
                let value = usize::from(value);
                match (bank, offset) {
                    (0x7E | 0x7F, _) => {
                        let at = (bank as usize - 0x7E) * BANK_7F + offset;
                        for (range, count) in ranges.iter().zip(&mut written) {
                            count.cpu += usize::from(range.contains(&at));
                        }
                    }
                    (_, 0x2181) => wmadd = (wmadd & !0xFF) | value,
                    (_, 0x2182) => wmadd = (wmadd & !0xFF00) | value << 8,
                    (_, 0x2183) => wmadd = (wmadd & !0x1_0000) | (value & 1) << 16,
                    (_, 0x2180) => {
                        wmdata_total += 1;
                        let at = wmadd & 0x1_FFFF;
                        for (range, count) in ranges.iter().zip(&mut written) {
                            count.wmdata += usize::from(range.contains(&at));
                        }
                        wmadd = (wmadd + 1) & 0x1_FFFF;
                    }
                    _ => {}
                }
            }
            for ((range, last), count) in ranges.iter().zip(&mut before).zip(&mut written) {
                let now = machine.wram()[range.clone()].to_vec();
                if now != *last {
                    count.frames += 1;
                    *last = now;
                }
            }
        }
        (written, wmdata_total)
    }

    /// The reference replays (`.work/replays`, `SSD_ROM_PATH` for the ROM) never write the extended flags'
    /// bytes, `$7F:FCFC` to `$7F:FDFF`, nor the upper work RAM above the save image, `$7F:F001` to `$7F:FFFF`, nor the
    /// mod state block, `$7F:FAFC` to `$7F:FBFF` (which lies inside the upper range, and is counted on its own too). A
    /// write is counted three ways: a CPU write to the range, a `WMDATA` write that lands in it, and a change of the
    /// range at a frame's end. The table is printed (`--nocapture`); the test fails on any count above zero.
    #[test]
    #[ignore = "needs SSD_ROM_PATH and the reference replays in .work/replays"]
    fn the_reference_replays_never_write_the_extended_flag_bank() {
        let raw = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let rom = ssd_rom::normalize(&raw, None).unwrap().bytes;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.work/replays");
        let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
            .expect("the reference replays")
            .map(|entry| entry.expect("a directory entry").path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "ssdreplay"))
            .collect();
        paths.sort();
        assert!(!paths.is_empty(), "no replay in {}", dir.display());
        let mut dirty = Vec::new();
        for path in &paths {
            let bytes = std::fs::read(path).unwrap();
            let replay = ssd_oracle::Replay::from_bytes(
                &bytes,
                ssd_rom::crc32(&rom),
                ssd_oracle::CORE_VERSION,
            )
            .expect("a replay of this ROM and core");
            let (counts, wmdata) = scan(&rom, &replay, &[FLAG_RANGE, UPPER_RANGE, MOD_RANGE]);
            let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            eprintln!(
                "{name:<28} frames {:>6}  flags: cpu {} wmdata {} frames {}  upper: cpu {} wmdata {} frames {}  mod: cpu {} wmdata {} frames {}  (wmdata writes {wmdata})",
                replay.frames(),
                counts[0].cpu,
                counts[0].wmdata,
                counts[0].frames,
                counts[1].cpu,
                counts[1].wmdata,
                counts[1].frames,
                counts[2].cpu,
                counts[2].wmdata,
                counts[2].frames,
            );
            if counts.iter().any(|c| *c != Writes::default()) {
                dirty.push(name);
            }
        }
        eprintln!("{} replays scanned", paths.len());
        assert!(dirty.is_empty(), "replays that write the range: {dirty:?}");
    }
}
