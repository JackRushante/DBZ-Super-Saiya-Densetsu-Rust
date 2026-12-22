//! The party of the moment (`party.set`, `$5D`, and `party.back`, `$5E`) and the guest of a battle of chosen fighters
//! (`battle.guest`, `$5F`): `docs/mods/scenes.md`, "The party of the moment".
//!
//! **Where the records are.** The game keeps a record of 32 bytes per character in the roster (`$7E:2800`), which a save
//! fills from the party and a load reads back by the party's list (`$7E:0190`): the party is that list and nothing else
//! (`docs/re/data/save-format.md`). A character out of the party keeps the high part of his BP in his snapshot's part of
//! the mod state block, and his wide level by character. So the party put aside is only the list of its members: their
//! records wait in the roster, as any character's out of the party does, and come back from it.
//!
//! **`party.set <characters>`.** The characters that have a record (a member of the party, or a character whose roster
//! record is his: a level that is not 0, his id at `+1C`), each once, at most nine, in their order. With none, nothing
//! happens. Else, when no party is aside, the party's members (the records in use, in slot order) are kept aside as a list;
//! when one is aside already, it stays aside and the party of the moment is replaced. Every record of the party goes to
//! the roster (with the roster's flags, its high part to the snapshot's), then each chosen character's record comes from
//! the roster into the next slot, in use, with his snapshot's high part; the other slots are emptied, and the list and the
//! count follow. HP and KI are as the records have them. A chosen character who is not a member of the party aside
//! comes as a `join` brings a fighter (`levels`, the chapter's `join_below`), against the highest level of the party
//! aside; the wrapper does that with the game's context.
//!
//! **`party.back`.** With a party aside, the party's records go to the roster and the party aside comes back from it,
//! in its order, and nothing is aside any more. What the fighters of the moment gained is in their records, so a member
//! keeps it, and a character who is not a member keeps it in his roster record.
//!
//! **The state** is at the block's `+F2` (`state::MOMENT`): its own marker `SSDp`, the nine ids of the party aside (`$FF`
//! past the last) and the guest of the next battle. The sidecar keeps the party aside with the save (`state::capture`).
//!
//! **`battle.guest <unit>`** gives the next battle of chosen fighters (`battle.with`, `battle.with.lose`, which take it on
//! their first frame) a fighter who is nobody: a record built from the unit's row as the game builds a temporary fighter's
//! (`03:BCF2`, and `tables`' `write_record` for a pack's row): the level, HP, KI, BP, byte `+0E`, the defence factor and
//! the class of the row, no EXP, and the character [`GUEST_CHARACTER`], whom nothing levels and no table of the game names. He
//! fights after the listed characters, and his record is dropped at the battle's end: he gains nothing.

use super::{
    Bus, CHARACTER_AT, HP_AT, IN_USE, LEVEL_AT, MAX_HP_AT, PARTY, PARTY_COUNT, PARTY_HIGH_AT,
    PARTY_ORDER, PARTY_SLOTS, RECORD, ROSTER, party_slot, put_back_to_roster, read_bytes,
    slot_record, snapshot_part, write_bytes,
};
use crate::mods::state::{self, ASIDE_PARTY_AT, GUEST_AT, MOMENT_MARK, MOMENT_MARKER_AT};
use ssd_mod::Family;

/// The opcodes.
pub(in crate::mods) const SET: u8 = 0x5D;
pub(in crate::mods) const BACK: u8 = 0x5E;
pub(in crate::mods) const GUEST: u8 = 0x5F;

/// The byte past the last id of the party aside.
const NONE: u8 = 0xFF;
/// The character id of a guest's record: past the twelve characters, so that no roster slot or wide level is his and his
/// record is known at the battle's end. Not 12: the battle's choice of the next fighter to pick a card (`01:BB3B`) passes
/// over a character 12, and with him not done the turn never ends. The level-up check leaves the guest out as it leaves
/// out 12 (`cast`'s wrapper of `03:8429`). The game keeps his BP at `$7E:4C27` (`$7E:4C00 + 3 * id`), past the snapshots
/// of the ids 0 to 12, in a part of the work RAM nothing else uses.
pub(in crate::mods) const GUEST_CHARACTER: u8 = state::CHARACTERS + 1;
/// The game's unit rows (`02:B214`, 14 bytes a unit, 105 units).
const UNIT_ROWS: u32 = 0x02_B214;
const UNIT_ROW_LEN: u32 = 14;
const GAME_UNITS: u8 = 105;

/// Whether the marker of the party of the moment is in place.
fn live(bus: &impl Bus) -> bool {
    read_bytes::<4>(bus, MOMENT_MARKER_AT) == MOMENT_MARK
}

/// Puts the marker in place, with no party aside and no guest, when it is not.
fn mark(bus: &mut impl Bus) {
    if !live(bus) {
        write_bytes(bus, ASIDE_PARTY_AT, &[NONE; PARTY_SLOTS]);
        bus.write(GUEST_AT, 0);
        write_bytes(bus, MOMENT_MARKER_AT, &MOMENT_MARK);
    }
}

/// The ids of the party aside, in its order (none without the marker).
pub(in crate::mods) fn aside(bus: &impl Bus) -> Vec<u8> {
    if !live(bus) {
        return Vec::new();
    }
    read_bytes::<PARTY_SLOTS>(bus, ASIDE_PARTY_AT)
        .into_iter()
        .take_while(|&id| id != NONE)
        .collect()
}

fn set_aside(bus: &mut impl Bus, ids: &[u8]) {
    let mut bytes = [NONE; PARTY_SLOTS];
    bytes[..ids.len()].copy_from_slice(ids);
    write_bytes(bus, ASIDE_PARTY_AT, &bytes);
}

/// The roster record of `id`, when it is his: a level that is not 0 and his id.
fn roster_record(bus: &impl Bus, id: u8) -> Option<[u8; RECORD]> {
    if id >= state::CHARACTERS {
        return None;
    }
    let record: [u8; RECORD] = read_bytes(bus, ROSTER + RECORD as u32 * u32::from(id));
    (record[CHARACTER_AT] == id && record[LEVEL_AT] != 0).then_some(record)
}

/// The characters of the party: the records with flags, in slot order.
fn members(bus: &impl Bus) -> Vec<u8> {
    (0..PARTY_SLOTS as u32)
        .map(|slot| slot_record(bus, slot).0)
        .filter(|record| record[0] != 0)
        .map(|record| record[CHARACTER_AT])
        .collect()
}

/// Every record of the party goes to the roster, its high part to the snapshot's.
fn to_roster(bus: &mut impl Bus) {
    for slot in 0..PARTY_SLOTS as u32 {
        let (record, high) = slot_record(bus, slot);
        if record[0] != 0 && record[CHARACTER_AT] < state::CHARACTERS {
            put_back_to_roster(bus, record, high);
        }
    }
}

/// Makes the party the characters `ids`, each from his roster record (those without one are left out), in use, with his
/// snapshot's high part; the other slots are emptied, and the list and the count follow.
fn from_roster(bus: &mut impl Bus, ids: &[u8]) {
    let records: Vec<([u8; RECORD], [u8; 2])> = ids
        .iter()
        .filter_map(|&id| roster_record(bus, id))
        .take(PARTY_SLOTS)
        .map(|mut record| {
            record[0] = IN_USE;
            // Whoever fell is out of the party after the next fight that is won: he comes back on his feet.
            if record[HP_AT as usize..][..2] == [0, 0] {
                let most: [u8; 2] = [record[MAX_HP_AT as usize], record[MAX_HP_AT as usize + 1]];
                record[HP_AT as usize..][..2].copy_from_slice(&most);
            }
            let high =
                snapshot_part(bus, record[CHARACTER_AT]).map_or([0, 0], |at| read_bytes(bus, at));
            (record, high)
        })
        .collect();
    for slot in 0..PARTY_SLOTS {
        let (record, high) = records.get(slot).copied().unwrap_or(([0; RECORD], [0; 2]));
        write_bytes(bus, PARTY + (RECORD * slot) as u32, &record);
        write_bytes(bus, PARTY_HIGH_AT + 2 * slot as u32, &high);
    }
    for (at, (record, _)) in records.iter().enumerate() {
        bus.write(PARTY_ORDER + at as u32, record[CHARACTER_AT]);
    }
    bus.write(PARTY_ORDER + records.len() as u32, NONE);
    bus.write(PARTY_COUNT, records.len() as u8);
}

/// `party.set` (see the module documentation). `false` when none of `characters` has a record: nothing is changed.
pub(in crate::mods) fn party_set(bus: &mut impl Bus, characters: &[u8]) -> bool {
    let party = members(bus);
    let mut chosen: Vec<u8> = Vec::new();
    for &id in characters {
        let has = party.contains(&id) && party_slot(bus, id).is_some()
            || roster_record(bus, id).is_some();
        if has && !chosen.contains(&id) && chosen.len() < PARTY_SLOTS {
            chosen.push(id);
        }
    }
    if chosen.is_empty() {
        return false;
    }
    let kept = aside(bus);
    let kept = if kept.is_empty() { party } else { kept };
    to_roster(bus);
    from_roster(bus, &chosen);
    mark(bus);
    set_aside(bus, &kept);
    true
}

/// `party.back` (see the module documentation).
pub(in crate::mods) fn party_back(bus: &mut impl Bus) {
    let kept = aside(bus);
    if kept.is_empty() {
        return;
    }
    to_roster(bus);
    from_roster(bus, &kept);
    set_aside(bus, &[]);
}

/// The party slots whose character is not a member of the party aside, with the highest level of that party's records
/// (their level bytes): the fighters a `party.set` brings in as a `join` does. `None` without a party aside.
pub(in crate::mods) fn newcomers(bus: &impl Bus) -> Option<(Vec<u32>, Vec<u32>)> {
    let kept = aside(bus);
    if kept.is_empty() {
        return None;
    }
    let slots = (0..PARTY_SLOTS as u32)
        .filter(|&slot| {
            let record = slot_record(bus, slot).0;
            record[0] >= IN_USE && !kept.contains(&record[CHARACTER_AT])
        })
        .collect();
    let records = kept.iter().map(|&id| ROSTER + RECORD as u32 * u32::from(id)).collect();
    Some((slots, records))
}

/// `battle.guest <unit>`: the guest of the next battle of chosen fighters.
pub(in crate::mods) fn guest(bus: &mut impl Bus, unit: u8) {
    mark(bus);
    bus.write(GUEST_AT, unit.saturating_add(1));
}

/// The guest of the battle that starts, forgotten as it is taken.
pub(in crate::mods) fn take_guest(bus: &mut impl Bus) -> Option<u8> {
    if !live(bus) {
        return None;
    }
    let guest = bus.read(GUEST_AT);
    bus.write(GUEST_AT, 0);
    guest.checked_sub(1)
}

/// The record of a guest of unit `unit`: from the pack's row of the unit, else the game's (units 0 to 104). `None` for a
/// unit that has neither.
pub(in crate::mods) fn guest_record(bus: &impl Bus, unit: u8) -> Option<[u8; RECORD]> {
    let row = ssd_mod::find(|address| bus.read(address), Family::Unit, u16::from(unit))
        .or_else(|| (unit < GAME_UNITS).then(|| UNIT_ROWS + UNIT_ROW_LEN * u32::from(unit)))?;
    let row: [u8; UNIT_ROW_LEN as usize] = read_bytes(bus, row);
    let mut record = [0; RECORD];
    record[0] = IN_USE;
    record[0x01] = unit;
    record[LEVEL_AT] = row[1];
    // HP and its maximum, KI and its maximum, the BP, the tie byte, the defence factor and the class.
    record[0x03..0x05].copy_from_slice(&row[2..4]);
    record[0x0A..0x0C].copy_from_slice(&row[2..4]);
    record[0x05..0x07].copy_from_slice(&row[7..9]);
    record[0x0C..0x0E].copy_from_slice(&row[7..9]);
    record[0x07..0x0A].copy_from_slice(&row[4..7]);
    record[0x0E] = row[10];
    record[0x17] = row[9];
    record[0x1B] = row[0];
    record[CHARACTER_AT] = GUEST_CHARACTER;
    Some(record)
}

#[cfg(test)]
mod tests {
    use super::super::tests::Memory;
    use super::*;
    use crate::mods::state::{BLOCK, MARKER, MARKER_AT, snapshot_high};

    /// A record of `character` at `level` with `hp` HP and 5 KI (maxima 250 and 60) and `exp` EXP.
    fn record(character: u8, level: u8, hp: u8, exp: u8) -> [u8; RECORD] {
        let mut bytes = [0_u8; RECORD];
        bytes[0] = IN_USE;
        bytes[LEVEL_AT] = level;
        bytes[3] = hp;
        bytes[5] = 5;
        bytes[0x0A] = 250;
        bytes[0x0C] = 60;
        bytes[0x0F] = exp;
        bytes[CHARACTER_AT] = character;
        bytes
    }

    fn get(memory: &Memory, address: u32, len: usize) -> Vec<u8> {
        (0..len as u32).map(|k| memory.read(address + k)).collect()
    }

    fn roster_at(id: u8) -> u32 {
        ROSTER + RECORD as u32 * u32::from(id)
    }

    fn snapshot(id: u8) -> u32 {
        BLOCK + snapshot_high(id).unwrap() as u32
    }

    /// A party of the characters `party`, each at level 30 with HP `100 + id` and the wide part `[id, 1]`; the roster holds
    /// the characters `roster` at level 40 (no flags, as the game leaves a character out of the party), and the block is
    /// live.
    fn game(party: &[u8], roster: &[u8]) -> Memory {
        let mut memory = Memory::default();
        write_bytes(&mut memory, MARKER_AT, &MARKER);
        for (slot, &id) in party.iter().enumerate() {
            write_bytes(&mut memory, PARTY + (RECORD * slot) as u32, &record(id, 30, 100 + id, 0));
            write_bytes(&mut memory, PARTY_HIGH_AT + 2 * slot as u32, &[id, 1]);
            memory.write(PARTY_ORDER + slot as u32, id);
        }
        memory.write(PARTY_ORDER + party.len() as u32, NONE);
        memory.write(PARTY_COUNT, party.len() as u8);
        for &id in roster {
            let mut out = record(id, 40, 200 + id, 0);
            out[0] = 0;
            write_bytes(&mut memory, roster_at(id), &out);
            write_bytes(&mut memory, snapshot(id), &[id, 2]);
        }
        memory
    }

    /// The party as a save keeps it: the records, the order, the count and the wide parts.
    fn party(memory: &Memory) -> Vec<u8> {
        let mut bytes = get(memory, PARTY, RECORD * PARTY_SLOTS);
        bytes.extend(get(memory, PARTY_ORDER, PARTY_SLOTS + 1));
        bytes.push(memory.read(PARTY_COUNT));
        bytes.extend(get(memory, PARTY_HIGH_AT, 2 * PARTY_SLOTS));
        bytes
    }

    #[test]
    fn a_party_of_one_is_set_and_the_whole_party_comes_back() {
        let mut memory = game(&[1, 2, 3], &[8]);
        let before = party(&memory);
        assert!(party_set(&mut memory, &[2]));
        assert_eq!(get(&memory, PARTY, RECORD), record(2, 30, 102, 0), "Piccolo alone, as he was");
        assert_eq!(get(&memory, PARTY + RECORD as u32, RECORD), vec![0; RECORD]);
        assert_eq!(get(&memory, PARTY_ORDER, 2), [2, NONE]);
        assert_eq!(memory.read(PARTY_COUNT), 1);
        assert_eq!(get(&memory, PARTY_HIGH_AT, 4), [2, 1, 0, 0], "his wide part goes with him");
        assert_eq!(aside(&memory), [1, 2, 3]);
        assert_eq!(get(&memory, roster_at(3), 4)[2..], [30, 103], "3 waits in the roster");
        assert_eq!(get(&memory, snapshot(3), 2), [3, 1], "with his wide part");
        // Piccolo fights: EXP, a level, his HP and a wide BP.
        write_bytes(&mut memory, PARTY + 2, &[31, 7]);
        memory.write(PARTY + 0x0F, 99);
        write_bytes(&mut memory, PARTY_HIGH_AT, &[5, 1]);
        party_back(&mut memory);
        let mut expected = before;
        expected[RECORD + 2] = 31;
        expected[RECORD + 3] = 7;
        expected[RECORD + 0x0F] = 99;
        let high = RECORD * PARTY_SLOTS + PARTY_SLOTS + 2;
        expected[high + 2] = 5;
        assert_eq!(party(&memory), expected, "the party as it was, Piccolo with what he gained");
        assert_eq!(aside(&memory), Vec::<u8>::new());
        party_back(&mut memory);
        assert_eq!(party(&memory), expected, "a second back changes nothing");
    }

    #[test]
    fn a_party_of_nine_goes_aside_and_a_character_named_twice_counts_once() {
        let all = [0, 1, 2, 3, 4, 5, 6, 7, 9];
        let mut memory = game(&all, &[8]);
        let before = party(&memory);
        assert!(party_set(&mut memory, &[8, 4, 8, 4]));
        assert_eq!(get(&memory, PARTY_ORDER, 3), [8, 4, NONE]);
        assert_eq!(memory.read(PARTY_COUNT), 2);
        assert_eq!(
            get(&memory, PARTY, RECORD),
            record(8, 40, 208, 0),
            "16 from the roster, in use"
        );
        assert_eq!(get(&memory, PARTY_HIGH_AT, 4), [8, 2, 4, 1]);
        assert_eq!(aside(&memory), all);
        assert_eq!(newcomers(&memory).map(|(slots, _)| slots), Some(vec![0]), "16 is no member");
        // Nine of the moment: all the party aside but one, and 16.
        assert!(party_set(&mut memory, &[8, 0, 1, 2, 3, 4, 5, 6, 7, 9]));
        assert_eq!(memory.read(PARTY_COUNT), 9);
        assert_eq!(get(&memory, PARTY_ORDER, 10), [8, 0, 1, 2, 3, 4, 5, 6, 7, NONE]);
        assert_eq!(aside(&memory), all, "a second set keeps the first party aside");
        party_back(&mut memory);
        assert_eq!(party(&memory), before);
        assert_eq!(
            get(&memory, roster_at(8), 4),
            [0, 0, 40, 208],
            "16 back in the roster, its flags kept"
        );
    }

    #[test]
    fn a_character_with_no_record_is_left_out_and_with_none_nothing_happens() {
        let mut memory = game(&[0, 1], &[]);
        let before = party(&memory);
        // 8 has no roster record, 12 is no character, 5's roster bytes are another character's.
        write_bytes(&mut memory, roster_at(5), &record(6, 10, 1, 0));
        assert!(!party_set(&mut memory, &[8, 12, 5]));
        assert_eq!(party(&memory), before);
        assert_eq!(aside(&memory), Vec::<u8>::new());
        assert!(party_set(&mut memory, &[8, 1]));
        assert_eq!(get(&memory, PARTY_ORDER, 2), [1, NONE]);
    }

    #[test]
    fn a_character_who_fell_comes_back_from_the_roster_on_his_feet() {
        let mut memory = game(&[1, 2], &[]);
        // 2 is down: his HP is 0 when the party of the moment is set.
        write_bytes(&mut memory, PARTY + RECORD as u32 + HP_AT, &[0, 0]);
        write_bytes(&mut memory, PARTY + RECORD as u32 + MAX_HP_AT, &[44, 1]);
        assert!(party_set(&mut memory, &[1]));
        party_back(&mut memory);
        assert_eq!(get(&memory, PARTY + RECORD as u32 + HP_AT, 2), [44, 1]);
        assert_eq!(get(&memory, PARTY + HP_AT, 2), [101, 0], "whoever stands keeps his HP");
    }

    #[test]
    fn without_the_blocks_marker_no_wide_part_is_written_or_read() {
        let mut memory = game(&[0, 1], &[8]);
        write_bytes(&mut memory, MARKER_AT, &[0; 4]);
        write_bytes(&mut memory, snapshot(0), &[0xEE, 0xEE]);
        party_set(&mut memory, &[8]);
        assert_eq!(get(&memory, PARTY_HIGH_AT, 2), [0, 0]);
        assert_eq!(get(&memory, snapshot(0), 2), [0xEE, 0xEE], "a neutral block is not written");
    }

    #[test]
    fn a_wide_bp_past_32_bits_goes_aside_and_back_whole() {
        let mut memory = game(&[0, 7], &[]);
        write_bytes(&mut memory, PARTY_HIGH_AT, &[0xFF, 0xFF, 0x34, 0x12]);
        let before = party(&memory);
        party_set(&mut memory, &[7]);
        assert_eq!(get(&memory, PARTY_HIGH_AT, 2), [0x34, 0x12]);
        assert_eq!(get(&memory, snapshot(0), 2), [0xFF, 0xFF], "Goku's whole high part waits");
        party_back(&mut memory);
        assert_eq!(party(&memory), before);
    }

    #[test]
    fn the_guest_is_taken_once_and_built_from_the_games_row() {
        let mut memory = Memory::default();
        assert_eq!(take_guest(&mut memory), None, "no marker, no guest");
        guest(&mut memory, 74);
        assert_eq!(aside(&memory), Vec::<u8>::new(), "a guest puts no party aside");
        assert_eq!(take_guest(&mut memory), Some(74));
        assert_eq!(take_guest(&mut memory), None);
        // Unit 3's row: class 2, level 20, HP 300, BP 70 000, KI 40, defence 6, tie 9.
        let row = [2, 20, 0x2C, 0x01, 0x70, 0x11, 0x01, 40, 0, 6, 9, 0, 0, 0];
        write_bytes(&mut memory, UNIT_ROWS + UNIT_ROW_LEN * 3, &row);
        let built = guest_record(&memory, 3).unwrap();
        assert_eq!(
            built[..0x0F],
            [IN_USE, 3, 20, 0x2C, 1, 40, 0, 0x70, 0x11, 1, 0x2C, 1, 40, 0, 9]
        );
        assert_eq!((built[0x17], built[0x1B], built[CHARACTER_AT]), (6, 2, GUEST_CHARACTER));
        assert_eq!(built[0x0F..0x12], [0, 0, 0], "no EXP");
        assert_eq!(
            guest_record(&memory, GAME_UNITS),
            None,
            "a unit past the game's with no row of the pack"
        );
    }
}
