//! The touch of a map object on a pack map. The original runs a scene when the party walks into some of its records
//! (`03:F0A7`, called with `X` the slot's offset by the proximity test `03:9544`): a table at `03:F0E9`, indexed by the
//! record, names the flag that stops it and the scene. Records 16, 17 and 18 (Zarbon, Dodoria and Frieza, drawn with map
//! 9's sprites) start scene `$16`, a scene of the original's story. On a pack map those three are people of the pack, whose
//! figures it redraws (`docs/mods/art.md`): their touch starts nothing, they block the way and speak their message
//! (`super::talk`).
//!
//! The hook is a Patch at `03:F0A7`, the routine's first instruction: for such a slot it returns at the RTL right after it
//! (`03:F0AC`). Any other record, and any original map, declines.

use super::maps::{self, OBJECT_SLOTS};
use crate::data as d;
use ssd_oracle::Ctx;

/// `03:F0A7`: the scene a touched object starts.
pub(super) const CONTACT_KEY: u32 = 0x03_F0A7;
/// `03:F0AC`: the routine's early RTL.
const CONTACT_RETURN: u32 = 0x03_F0AC;
/// The talk key of an object (the second byte of its slot) is its record plus this.
const KEY_BASE: u8 = 0x30;
/// The records whose touch starts nothing on a pack map.
const PEOPLE_RECORDS: [u8; 3] = [16, 17, 18];

/// Whether the touch of the object with the talk key `key` on `map` starts nothing.
fn is_person(map: u8, key: u8) -> bool {
    maps::is_pack(map)
        && key.checked_sub(KEY_BASE).is_some_and(|record| PEOPLE_RECORDS.contains(&record))
}

/// `03:F0A7` (see the module documentation).
pub(super) fn contact_wrapper(ctx: &mut Ctx<'_>) {
    let map = ctx.peek8(d::MAP_ID);
    let key = ctx.peek8(OBJECT_SLOTS + u32::from(ctx.x()) + 1);
    ctx.resume_at(if is_person(map, key) { CONTACT_RETURN } else { CONTACT_KEY });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_records_16_to_18_of_a_pack_map_are_people() {
        for record in 0..72 {
            assert_eq!(is_person(64, record + KEY_BASE), (16..=18).contains(&record), "{record}");
            assert!(!is_person(9, record + KEY_BASE), "an original map keeps its scenes: {record}");
        }
        assert!(!is_person(64, 0), "an empty slot");
    }
}
