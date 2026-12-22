//! **`unit.fuse <character>, <unit>`** (`$49`, `docs/mods/scenes.md`): a party member becomes the stronger unit of a
//! fusion (Piccolo with Kami), for good.
//!
//! The member's record takes the unit id (its commands, class and battle picture, as `unit.set` does), and its stats rise
//! to the unit's row: the unit's HP, KI and BP are those of a member at the row's own level, and a member above that level
//! gets them as a form gets them in the main story (`free-progression.md`, "The forms and the story's gifts"): HP and KI
//! times `(L + 5) / (R + 5)`, BP times its cube, `L` the member's level and `R` the row's. None of the three falls below
//! what the member had. The level, the EXP and the other bytes of the record are not touched, and the HP and the KI keep
//! their share of the new maxima.
//!
//! The row is the pack's (`[[unit]]`), else the original's; a unit without a row, or a character who is not in the party,
//! changes nothing. The BP goes to the record (24 bits) and, where the mod state block is live, to the wide part of its
//! slot; the BP snapshot the end of a fight restores from (`$7E:4C00`) and the character's roster record follow, so that
//! neither a battle nor a save and load takes the fusion back.

use super::{
    Bus, LEVEL_AT, PARTY, PARTY_HIGH_AT, RECORD, party_slot, put_back_to_roster, slot_record,
    snapshot_part, state, write_bytes,
};

/// `02:B214`: the original's unit rows, 14 bytes each, 105 of them (`scaling`'s table).
const UNIT_STATS: u32 = 0x02_B214;
const UNIT_ROW_LEN: u32 = 14;
const UNIT_ROWS: u16 = 105;
/// The offsets in a unit row of the level, the HP, the BP (24 bits) and the KI.
const ROW_LEVEL: u32 = 1;
const ROW_HP: u32 = 2;
const ROW_BP: u32 = 4;
const ROW_KI: u32 = 7;
/// The offsets in a record of the unit, the HP, the KI, the BP (24 bits), the maximum HP and the maximum KI.
const UNIT_AT: usize = 0x01;
const HP_AT: usize = 0x03;
const KI_AT: usize = 0x05;
const BP_AT: usize = 0x07;
const MAX_HP_AT: usize = 0x0A;
const MAX_KI_AT: usize = 0x0C;
/// The largest BP a record alone holds.
const NARROW_BP: u64 = 0xFF_FFFF;

/// The stats of a unit's row.
struct Row {
    level: u8,
    hp: u16,
    ki: u16,
    bp: u32,
}

/// The row of `unit`: its pack row, else its row of the original table.
fn row(bus: &impl Bus, unit: u8) -> Option<Row> {
    let at = ssd_mod::find(|address| bus.read(address), ssd_mod::Family::Unit, u16::from(unit))
        .or_else(|| {
            (u16::from(unit) < UNIT_ROWS).then(|| UNIT_STATS + u32::from(unit) * UNIT_ROW_LEN)
        })?;
    let word = |k: u32| u16::from_le_bytes([bus.read(at + k), bus.read(at + k + 1)]);
    Some(Row {
        level: bus.read(at + ROW_LEVEL),
        hp: word(ROW_HP),
        ki: word(ROW_KI),
        bp: u32::from(word(ROW_BP)) | u32::from(bus.read(at + ROW_BP + 2)) << 16,
    })
}

impl Row {
    /// The row's HP, KI and BP for a member of `level`: as they are at the row's level or below it, and above it the form's
    /// rise `(level + 5) / (row level + 5)` (BP: its cube). A row without a level is taken as it is.
    fn for_level(&self, level: u16) -> (u16, u16, u64) {
        if self.level == 0 || level <= u16::from(self.level) {
            return (self.hp, self.ki, u64::from(self.bp));
        }
        let (up, down) = (u64::from(level) + 5, u64::from(self.level) + 5);
        let linear = |value: u16| (u64::from(value) * up / down).min(u64::from(u16::MAX)) as u16;
        let bp = u128::from(self.bp) * u128::from(up).pow(3) / u128::from(down).pow(3);
        (linear(self.hp), linear(self.ki), u64::try_from(bp).unwrap_or(u64::MAX))
    }
}

/// The level of `character`, whose record has `byte`: past 99 it is in the mod state (`levels::effective_level`, read here
/// through the bus).
fn level_of(bus: &impl Bus, character: u8, byte: u8) -> u16 {
    let live = (state::LEVELS_MARKER_AT..).zip(state::LEVELS_MARK).all(|(at, b)| bus.read(at) == b);
    if character >= state::CHARACTERS || !live {
        return u16::from(byte);
    }
    let at = state::wide_level_at(character);
    state::level_agreeing(u16::from_le_bytes([bus.read(at), bus.read(at + 1)]), byte)
}

/// A current value after its maximum went from `old_max` to `new_max`: the same share of it, and still standing when it
/// was (`value` is not 0).
fn keep_share(value: u16, old_max: u16, new_max: u16) -> u16 {
    if old_max == 0 || value >= old_max {
        return new_max;
    }
    let share =
        (u32::from(value) * u32::from(new_max) + u32::from(old_max) / 2) / u32::from(old_max);
    (share as u16).clamp(u16::from(value > 0), new_max)
}

/// `unit.fuse`: see the module documentation.
pub(super) fn fuse(bus: &mut impl Bus, character: u8, unit: u8) {
    let Some(slot) = party_slot(bus, character) else { return };
    let Some(row) = row(bus, unit) else { return };
    let (mut record, high) = slot_record(bus, slot);
    let (hp, ki, bp) = row.for_level(level_of(bus, character, record[LEVEL_AT]));
    let word = |record: &[u8; RECORD], at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
    let set = |record: &mut [u8; RECORD], at: usize, value: u16| {
        record[at..at + 2].copy_from_slice(&value.to_le_bytes());
    };
    for (now, max, stat) in [(HP_AT, MAX_HP_AT, hp), (KI_AT, MAX_KI_AT, ki)] {
        let (old_max, value) = (word(&record, max), word(&record, now));
        let new_max = old_max.max(stat);
        set(&mut record, max, new_max);
        set(&mut record, now, keep_share(value, old_max, new_max));
    }
    // The BP: wide where the block is live, else 24 bits.
    let wide = snapshot_part(bus, character).is_some();
    let old = state::wide(
        u32::from(record[BP_AT])
            | u32::from(record[BP_AT + 1]) << 8
            | u32::from(record[BP_AT + 2]) << 16,
        if wide { u16::from_le_bytes(high) } else { 0 },
    );
    let new = old.max(bp);
    let (low, upper) = if wide { state::split(new) } else { (new.min(NARROW_BP) as u32, 0) };
    record[BP_AT..BP_AT + 3].copy_from_slice(&low.to_le_bytes()[..3]);
    record[UNIT_AT] = unit;
    write_bytes(bus, PARTY + (RECORD as u32) * slot, &record);
    if wide {
        write_bytes(bus, PARTY_HIGH_AT + 2 * slot, &upper.to_le_bytes());
    }
    // What a fight's end restores the BP from, and the roster's record (the load rebuilds the party from it).
    write_bytes(bus, state::snapshot_at(character), &low.to_le_bytes()[..3]);
    put_back_to_roster(bus, record, upper.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::super::tests::Memory;
    use super::super::{CHARACTER_AT, ROSTER, read_bytes};
    use super::*;

    const KAMI: u8 = 5;

    /// A memory with a record of character 2 in slot 1, level 40, 100 of 200 HP, 30 of 60 KI, 1 000 BP; and the original's
    /// unit row `KAMI` of level 30: 400 HP, 90 KI, 5 000 BP.
    fn piccolo() -> Memory {
        let mut memory = Memory::default();
        let mut record = [0_u8; RECORD];
        record[0] = 0xC0;
        record[UNIT_AT] = 3;
        record[LEVEL_AT] = 40;
        record[HP_AT] = 100;
        record[MAX_HP_AT] = 200;
        record[KI_AT] = 30;
        record[MAX_KI_AT] = 60;
        record[BP_AT..BP_AT + 3].copy_from_slice(&1_000_u32.to_le_bytes()[..3]);
        record[0x0F..0x12].copy_from_slice(&[7, 8, 9]);
        record[CHARACTER_AT] = 2;
        write_bytes(&mut memory, PARTY + RECORD as u32, &record);
        let at = UNIT_STATS + u32::from(KAMI) * UNIT_ROW_LEN;
        write_bytes(&mut memory, at, &[0, 30, 0x90, 0x01, 0x88, 0x13, 0, 90, 0]);
        memory
    }

    fn record(memory: &Memory) -> [u8; RECORD] {
        read_bytes(memory, PARTY + RECORD as u32)
    }

    #[test]
    fn a_member_above_the_rows_level_gets_the_forms_rise_and_keeps_level_exp_and_share() {
        let mut memory = piccolo();
        fuse(&mut memory, 2, KAMI);
        let record = record(&memory);
        assert_eq!(record[UNIT_AT], KAMI);
        assert_eq!(record[LEVEL_AT], 40, "the level");
        assert_eq!(record[0x0F..0x12], [7, 8, 9], "the EXP");
        // Level 40 against the row's 30: 45 / 35 for HP and KI, its cube for BP.
        assert_eq!(u16::from_le_bytes([record[MAX_HP_AT], record[MAX_HP_AT + 1]]), 400 * 45 / 35);
        assert_eq!(u16::from_le_bytes([record[MAX_KI_AT], record[MAX_KI_AT + 1]]), 90 * 45 / 35);
        assert_eq!(
            u32::from(record[BP_AT])
                | u32::from(record[BP_AT + 1]) << 8
                | u32::from(record[BP_AT + 2]) << 16,
            5_000 * 45 * 45 * 45 / (35 * 35 * 35)
        );
        // Half the HP and half the KI before, half after.
        assert_eq!(u16::from_le_bytes([record[HP_AT], record[HP_AT + 1]]), 257);
        assert_eq!(u16::from_le_bytes([record[KI_AT], record[KI_AT + 1]]), 58);
    }

    #[test]
    fn a_level_above_99_counts_whole() {
        let mut memory = piccolo();
        memory.write(PARTY + RECORD as u32 + LEVEL_AT as u32, 99);
        write_bytes(&mut memory, state::LEVELS_MARKER_AT, &state::LEVELS_MARK);
        write_bytes(&mut memory, state::wide_level_at(2), &150_u16.to_le_bytes());
        fuse(&mut memory, 2, KAMI);
        let bp = |memory: &Memory| {
            let record = record(memory);
            u32::from_le_bytes([record[BP_AT], record[BP_AT + 1], record[BP_AT + 2], 0])
        };
        assert_eq!(bp(&memory), 434_271, "5 000 * (155 / 35)^3: level 150, not 99");
        assert_eq!(record(&memory)[LEVEL_AT], 99, "the record's byte stays");
        // A wide level the byte does not agree with is an older one's: the byte counts.
        let mut memory = piccolo();
        write_bytes(&mut memory, state::LEVELS_MARKER_AT, &state::LEVELS_MARK);
        write_bytes(&mut memory, state::wide_level_at(2), &150_u16.to_le_bytes());
        fuse(&mut memory, 2, KAMI);
        assert_eq!(bp(&memory), 5_000 * 45 * 45 * 45 / (35 * 35 * 35));
    }

    #[test]
    fn a_member_at_or_below_the_rows_level_gets_the_row_and_never_less_than_he_had() {
        let mut memory = piccolo();
        memory.write(PARTY + RECORD as u32 + LEVEL_AT as u32, 20);
        // He had more KI than the row gives.
        write_bytes(&mut memory, PARTY + RECORD as u32 + MAX_KI_AT as u32, &300_u16.to_le_bytes());
        fuse(&mut memory, 2, KAMI);
        let record = record(&memory);
        assert_eq!(u16::from_le_bytes([record[MAX_HP_AT], record[MAX_HP_AT + 1]]), 400);
        assert_eq!(
            u16::from_le_bytes([record[MAX_KI_AT], record[MAX_KI_AT + 1]]),
            300,
            "never less"
        );
        assert_eq!(u32::from(record[BP_AT]) | u32::from(record[BP_AT + 1]) << 8, 5_000);
    }

    #[test]
    fn the_snapshot_and_the_roster_follow_and_the_block_gets_the_wide_bp() {
        let mut memory = piccolo();
        for (k, &byte) in state::MARKER.iter().enumerate() {
            memory.write(state::MARKER_AT + k as u32, byte);
        }
        memory.write(ROSTER + 0x40, 0x80);
        fuse(&mut memory, 2, KAMI);
        let bp: [u8; RECORD] = record(&memory);
        assert_eq!(
            read_bytes::<3>(&memory, state::snapshot_at(2)),
            [bp[BP_AT], bp[BP_AT + 1], bp[BP_AT + 2]]
        );
        let roster: [u8; RECORD] = read_bytes(&memory, ROSTER + 0x40);
        assert_eq!(
            (roster[0], roster[UNIT_AT]),
            (0x80, KAMI),
            "the roster keeps its flags and takes the unit"
        );
        assert_eq!(roster[HP_AT..MAX_KI_AT + 2], bp[HP_AT..MAX_KI_AT + 2]);
    }

    #[test]
    fn a_character_out_of_the_party_or_a_unit_without_a_row_changes_nothing() {
        let mut memory = piccolo();
        let before = record(&memory);
        fuse(&mut memory, 7, KAMI);
        fuse(&mut memory, 2, 200);
        assert_eq!(record(&memory), before);
        assert_eq!(memory.read(state::snapshot_at(2)), 0);
    }

    #[test]
    fn the_share_survives_a_dead_member_and_a_zero_maximum() {
        assert_eq!(keep_share(0, 200, 300), 0);
        assert_eq!(keep_share(1, 200, 300), 2);
        assert_eq!(keep_share(1, 1000, 100), 1, "still standing");
        assert_eq!(keep_share(200, 200, 300), 300);
        assert_eq!(keep_share(0, 0, 300), 300);
    }
}
