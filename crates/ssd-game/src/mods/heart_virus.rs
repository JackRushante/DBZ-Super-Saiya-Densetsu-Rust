//! The heart virus: a status of one party member for one story battle (`battle.drain <character>, <percent>`,
//! `docs/mods/scenes.md`). When a round is over the member loses a share of his maximum KI, so he begins the next round
//! with less. The battle in progress keeps who and how much ([`super::story_battle`]), and forgets them with the battle.

use super::scene_ext::Bus;

/// The party's records, 32 bytes each, nine of them.
const PARTY: u32 = 0x7E_0B00;
const SLOTS: u32 = 9;
const RECORD: u32 = 0x20;
/// A record's flags: in use (bits 7 and 6), and bit 6 for one who stands.
const IN_USE: u8 = 0xC0;
/// A record's character, its KI and its maximum KI (words).
const CHARACTER: u32 = 0x1C;
const KI: u32 = 0x05;
const MAX_KI: u32 = 0x0C;

/// What the virus takes from a maximum KI: `percent` of it, at least 1 while there is KI to take.
fn share(maximum: u16, percent: u8) -> u16 {
    let share = u32::from(maximum) * u32::from(percent) / 100;
    u16::try_from(share.max(1)).unwrap_or(u16::MAX)
}

/// One round's drain: the standing member of `character` loses `percent` of his maximum KI, never going below 0.
/// Nothing for a character who is not in the party or who is down.
pub(super) fn drain(bus: &mut impl Bus, character: u8, percent: u8) {
    for slot in 0..SLOTS {
        let record = PARTY + RECORD * slot;
        if bus.read(record) & IN_USE != IN_USE || bus.read(record + CHARACTER) != character {
            continue;
        }
        let word = |at: u32| u16::from(bus.read(at)) | u16::from(bus.read(at + 1)) << 8;
        let (current, maximum) = (word(record + KI), word(record + MAX_KI));
        let left = current.saturating_sub(share(maximum, percent));
        for (k, byte) in left.to_le_bytes().into_iter().enumerate() {
            bus.write(record + KI + k as u32, byte);
        }
        return;
    }
}
