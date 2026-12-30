//! The fighters of a saved game who still have the battle power of a form. Before 0.7.15 a fighter who fell transformed
//! took the form's battle power, and at times its unit, out of the battle for good ([`super::fallen`]). The HD menus
//! offer to put him right when such a save is loaded (`menu::power`); nothing here changes anything by itself.
//!
//! Only in a chapter with its own levels from 48 on ([`chapter_levels_in`]), whose fighters transform and whose
//! battle power has its wide part. There, outside a battle, a fighter is told by:
//!
//! - **his unit**: a form's, which no one has outside a battle. His own power is the form's percentages worked back;
//! - **his power**, when his unit is his own: it is to the last digit what a fighter with the power of his level table and
//!   nothing more has who fell in a form at some level from 48 on and rose from there to the one he has. What he should
//!   have is then the table's power. A fighter with any other raise (an object, a gift of the story, a wish, a save from
//!   the main game that had them) is left alone: neither the level he fell at nor what was his can be told from the sum.

use super::fallen;
use super::levels::{LEVEL_POINTERS, ROW_LEN};
use super::progression::chapter_levels_in;
use super::scene_ext::Bus;
use super::state::{self, BLOCK, PARTY_SLOTS, party_record};
use super::super_saiyan::super_saiyan_bp;
use super::{forms, super_saiyan};
use ssd_menus::levels::{Anchor, CHAPTER_LEVEL};
use ssd_mod::Family;
use ssd_oracle::HostEvent;

const IN_USE: u8 = 0x80;
const UNIT: u32 = 0x01;
const LEVEL: u32 = 0x02;
const BP: u32 = 0x07;
const CHARACTER: u32 = 0x1C;
/// The characters with a level table of the game's.
const WITH_TABLE: u8 = 8;

/// A fighter who has the battle power of a form, and what he has once he is put right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptPower {
    pub character: u8,
    pub now: u64,
    pub after: u64,
    /// His own unit.
    unit: u8,
    /// The bus addresses of his record and of the high part of its battle power.
    record: u32,
    high_at: u32,
}

impl KeptPower {
    /// The writes that put him right.
    #[must_use]
    pub fn events(&self) -> Vec<HostEvent> {
        let (low, high) = state::split(self.after);
        vec![
            HostEvent::Wram { address: self.record + UNIT, bytes: vec![self.unit] },
            HostEvent::Wram { address: self.record + BP, bytes: low.to_le_bytes()[..3].to_vec() },
            HostEvent::Wram { address: self.high_at, bytes: high.to_le_bytes().to_vec() },
        ]
    }
}

/// The game's memory, to read only.
struct Image<F>(F);

impl<F: Fn(u32) -> u8> Bus for Image<F> {
    fn read(&self, address: u32) -> u8 {
        (self.0)(address)
    }

    fn write(&mut self, address: u32, _: u8) {
        unreachable!("a look at the fighters writes nothing (${address:06X})");
    }
}

/// The fighters of the party and of the roster who have the battle power of a form, in the game's memory as `read` reads
/// it on the map (a bus reader). `by_power`: those with their own unit too.
#[must_use]
pub fn kept_powers(read: impl Fn(u32) -> u8, by_power: bool) -> Vec<KeptPower> {
    let bus = Image(read);
    let wide = (0..4).all(|k| bus.read(state::MARKER_AT + k) == state::MARKER[k as usize]);
    if !wide || chapter_levels_in(&bus.0).is_none() {
        return Vec::new();
    }
    let mut places: Vec<(u8, u32, u32)> = (0..PARTY_SLOTS)
        .map(|slot| (party_record(slot), BLOCK + state::PARTY_HIGH as u32 + 2 * slot))
        .filter(|&(record, _)| bus.read(record) & IN_USE != 0)
        .map(|(record, high_at)| (bus.read(record + CHARACTER), record, high_at))
        .collect();
    // The roster has an older copy of who is in the party.
    for id in 0..state::CHARACTERS {
        let record = fallen::roster_record(id);
        if places.iter().all(|place| place.0 != id) && bus.read(record + CHARACTER) == id {
            let high_at = BLOCK + state::snapshot_high(id).unwrap_or(0) as u32;
            places.push((id, record, high_at));
        }
    }
    places
        .into_iter()
        .filter_map(|(id, record, high_at)| kept(&bus, by_power, id, record, high_at))
        .collect()
}

fn value(bus: &impl Bus, at: u32, len: u32) -> u64 {
    (0..len).map(|k| u64::from(bus.read(at + k)) << (8 * k)).sum()
}

fn kept(
    bus: &impl Bus,
    by_power: bool,
    character: u8,
    record: u32,
    high_at: u32,
) -> Option<KeptPower> {
    let now = value(bus, record + BP, 3) | value(bus, high_at, 2) << 24;
    let growth = Growth::of(bus, character);
    let level = level_of(bus, character, record);
    let tabled =
        |percents| growth.as_ref().and_then(|growth| fell_and_rose(growth, level, percents, now));
    let own = bus.read(record + UNIT);
    let (unit, after) = match fallen::before(bus, record) {
        Some(before) => {
            let after = tabled(before.percents).unwrap_or_else(|| lowered(now, before.percents));
            (before.unit, after)
        }
        None if by_power => {
            let raises = super_saiyan::raises(bus, own);
            let mut raises = raises.into_iter().chain(forms::raises(bus, character, own));
            (own, raises.find_map(tabled)?)
        }
        None => return None,
    };
    (after < now).then_some(KeptPower { character, now, after, unit, record, high_at })
}

/// `bp` raised to `percents`, as the forms raise it.
fn raised(bp: u64, percents: [u16; 2]) -> u64 {
    percents.iter().fold(bp, |bp, &percent| super_saiyan_bp(bp, percent, true))
}

/// The battle power that `percents` raised to `now`.
fn lowered(now: u64, percents: [u16; 2]) -> u64 {
    percents.iter().rev().fold(now, |bp, &percent| (bp * 100).div_ceil(u64::from(percent.max(1))))
}

/// The table's battle power at `level`, when `now` is what a fighter has who had the table's at some level of the
/// chapter, kept it raised to `percents`, and gained the table's from there on.
fn fell_and_rose(growth: &Growth, level: u16, percents: [u16; 2], now: u64) -> Option<u64> {
    let own = growth.at(level);
    (CHAPTER_LEVEL..=level)
        .map(|fell| growth.at(fell))
        .any(|then| raised(then, percents) + (own - then) == now)
        .then_some(own)
}

/// The level of `character`, whose record is at `record`: past 99 the wide one.
fn level_of(bus: &impl Bus, character: u8, record: u32) -> u16 {
    let byte = bus.read(record + LEVEL);
    let marked =
        (0..4).all(|k| bus.read(state::LEVELS_MARKER_AT + k) == state::LEVELS_MARK[k as usize]);
    if character >= state::CHARACTERS || !marked {
        return u16::from(byte);
    }
    state::level_agreeing(value(bus, state::wide_level_at(character), 2) as u16, byte)
}

/// The battle power a character's levels alone give in a chapter, from level 48 on.
struct Growth {
    /// What each row of the table gives, level 1 first.
    gains: Vec<u64>,
    /// The table's end, from which the levels go on.
    end: Anchor,
}

impl Growth {
    /// By the rows the level-up follows there (`level_sheet`): a pack's 100, or the game's 48 with the character's share;
    /// `None` for a character without either.
    fn of(bus: &impl Bus, character: u8) -> Option<Self> {
        let read = |at| bus.read(at);
        let pack = ssd_mod::find(read, Family::LevelRows, u16::from(character));
        let (rows, count, percent) = match pack {
            Some(rows) => (rows, u16::from(ssd_mod::chapter::MAX_LEVEL), 100),
            None if character < WITH_TABLE => {
                let pointer = value(bus, LEVEL_POINTERS + 2 * u32::from(character), 2) as u32;
                let percent = chapter_levels_in(read)?.bp_percent_of(character);
                (0x02_0000 | pointer, CHAPTER_LEVEL, percent)
            }
            None => return None,
        };
        let gains: Vec<u64> =
            (0..u32::from(count)).map(|row| value(bus, rows + ROW_LEN * row, 3)).collect();
        let end = Anchor::of_rows(gains.iter().map(|&bp| (bp, 0, 0, 0, 0)))?;
        Some(Self { gains, end: end.with_bp_percent(percent) })
    }

    fn at(&self, level: u16) -> u64 {
        if level < self.end.level {
            self.gains[..usize::from(level)].iter().sum()
        } else {
            self.end.at(level).bp
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A table of 100 rows, `120 * level^2` each: a power of 8,857,200 at level 60.
    fn growth() -> Growth {
        let gains: Vec<u64> = (1..=100).map(|level: u64| 120 * level * level).collect();
        let end = Anchor::of_rows(gains.iter().map(|&bp| (bp, 0, 0, 0, 0))).unwrap();
        Growth { gains, end }
    }

    #[test]
    fn only_the_power_of_a_fall_in_a_form_and_the_levels_since_is_told() {
        let growth = growth();
        let own = growth.at(72);
        for percents in [[200, 100], [250, 100], [200, 300]] {
            for fell in [48, 60, 72] {
                let then = growth.at(fell);
                let now = raised(then, percents) + own - then;
                assert_eq!(fell_and_rose(&growth, 72, percents, now), Some(own));
                for other in [now - 1, now + 1, now + 50_000] {
                    assert_eq!(fell_and_rose(&growth, 72, percents, other), None, "{other}");
                }
            }
            assert_eq!(fell_and_rose(&growth, 72, percents, own), None, "he is well");
            assert_eq!(lowered(raised(own, percents), percents), own);
        }
        // Raised by other means, or with a raise of his own when he fell.
        for now in [own + own / 2, 2 * (own + 1000), 3 * own] {
            assert_eq!(fell_and_rose(&growth, 72, [200, 100], now), None);
        }
    }
}
