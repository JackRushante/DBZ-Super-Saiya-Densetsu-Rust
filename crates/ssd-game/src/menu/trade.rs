//! How many units a trade of the HD shop is for. The original sells and buys one unit at a time, and it still makes the
//! trade: the A on an entry the player can trade more than one of opens a counter instead of reaching the game; the A
//! that closes it is the original's own trade of one unit, and once the original has made it the host does the same for
//! the other units ([`Keeper::trade_more`] for the bag, [`settle`] for the money). A press the original refuses therefore
//! trades nothing, and the state after it is the one that many trades of one unit leave.
//!
//! An entry with one unit to trade, or one the original refuses, never opens it: the A goes to the game as it is.

use super::keeper::Keeper;
use super::skin::shop_entries;
use crate::cheats::sale_extra;
use crate::data as d;
use crate::mods::PackShop;
use ssd_menus::Labels;
use ssd_menus::screens::shop::{Count, Trade};
use ssd_oracle::{HostEvent, Joypad};

/// The tag of the application event of a trade of several units: its payload ([`Deal::payload`]) puts the same units in a
/// replay's bag, or takes them out.
pub const TRADE_TAG: u8 = 8;
/// The most money the game holds.
const MAX_ZENI: u32 = 999;
/// The steps of the shop's lists, where an A trades, and the ones a trade that was made goes on with.
const SELL_LIST: u8 = 2;
const SOLD: std::ops::RangeInclusive<u8> = 3..=4;
const BUY_LIST: u8 = 7;
const BOUGHT: std::ops::RangeInclusive<u8> = 8..=9;
/// The frames the A of the trade is held for the original at the most, and the frames it takes to answer.
const HOLD: u8 = 4;
const ANSWER: u8 = 30;
/// A direction held repeats after this many frames, and then every few.
const REPEAT_AFTER: u8 = 20;
const REPEAT_EVERY: u8 = 3;
/// The units Up and Down change.
const LEAP: u16 = 10;

/// What the entry under the cursor can be traded for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Offer {
    trade: Trade,
    row: u8,
    object: u8,
    /// The most units: the stack's, or what the bag holds and the money pays.
    max: u16,
    /// What a unit changes the money by.
    unit: u32,
    zeni: u32,
}

/// The units of a trade the original has made one of: the host makes the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Deal {
    pub trade: Trade,
    /// The row of the list, and the object on it.
    pub row: u8,
    pub object: u8,
    /// The units left to trade.
    pub more: u16,
    /// The money the whole trade gives or takes, as the counter told it (not in the event: a replay has the writes).
    pub zeni: u16,
}

impl Deal {
    /// The bytes of the event [`TRADE_TAG`]: 0 a sale or 1 a purchase, the row, the object, the units (two bytes).
    pub(super) fn payload(self) -> Vec<u8> {
        let [low, high] = self.more.to_le_bytes();
        vec![u8::from(self.trade == Trade::Buy), self.row, self.object, low, high]
    }

    pub(super) fn from_payload(payload: &[u8]) -> Result<Self, String> {
        let &[trade @ (0 | 1), row, object, low, high] = payload else {
            return Err(format!("a trade event of {} bytes", payload.len()));
        };
        let trade = if trade == 1 { Trade::Buy } else { Trade::Sell };
        Ok(Self { trade, row, object, more: u16::from_le_bytes([low, high]), zeni: 0 })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Closed,
    /// The player chooses how many.
    Open { offer: Offer, count: u16 },
    /// The original has the A of the trade, and has not answered yet.
    Asked { offer: Offer, count: u16, frames: u8 },
}

/// The counter of the shop.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Counter {
    phase: Phase,
    /// The joypad of the frame before, and how long its direction has been held.
    before: Joypad,
    held: u8,
    /// The A or B that closed the counter is still held: the game does not get it.
    swallow: bool,
}

fn read(wram: &[u8], address: u32) -> u8 {
    wram.get((address - 0x7E_0000) as usize).copied().unwrap_or(0)
}

fn word(wram: &[u8], address: u32) -> u32 {
    u32::from(read(wram, address)) | u32::from(read(wram, address + 1)) << 8
}

/// What the A on the entry under the cursor would trade, when that is more than one unit.
pub(super) fn offer(
    wram: &[u8],
    labels: &Labels,
    keeper: &Keeper,
    shops: &[PackShop],
) -> Option<Offer> {
    if read(wram, d::MESSAGE_STATE) != 0 {
        return None;
    }
    let (trade, entries) = shop_entries(wram, labels, keeper, shops);
    let trade = trade?;
    let list = if trade == Trade::Sell { SELL_LIST } else { BUY_LIST };
    if read(wram, d::SHOP_STEP) != list {
        return None;
    }
    let row = read(wram, d::MENU_ROW);
    let entry = entries.get(usize::from(row))?;
    let price = entry.price?;
    let zeni = word(wram, d::ZENI);
    let (max, unit) = match trade {
        Trade::Sell => {
            let usual = labels.objects.get(usize::from(entry.object)).and_then(|label| label.price);
            (entry.units?, u32::from(price) + usual.map_or(0, |usual| sale_extra(wram, usual)))
        }
        Trade::Buy => {
            let paid = zeni.checked_div(u32::from(price)).unwrap_or(u32::MAX);
            let room = keeper.room_for(labels, entry.object);
            (room.min(u16::try_from(paid).unwrap_or(u16::MAX)), u32::from(price))
        }
    };
    (max > 1).then_some(Offer { trade, row, object: entry.object, max, unit, zeni })
}

impl Offer {
    /// The money the player has after `count` units.
    fn after(&self, count: u16) -> u32 {
        let total = self.unit.saturating_mul(u32::from(count));
        match self.trade {
            Trade::Sell => (self.zeni + total).min(MAX_ZENI),
            Trade::Buy => self.zeni.saturating_sub(total),
        }
    }

    /// The money `count` units give or take.
    fn moves(&self, count: u16) -> u16 {
        self.after(count).abs_diff(self.zeni) as u16
    }
}

impl Counter {
    /// What the shop's screen shows of it.
    pub(super) fn view(&self) -> Option<Count> {
        let (Phase::Open { offer, count } | Phase::Asked { offer, count, .. }) = self.phase else {
            return None;
        };
        let after = offer.after(count);
        Some(Count {
            units: count,
            max: offer.max,
            zeni: offer.moves(count),
            after: after as u16,
            full: offer.trade == Trade::Sell && after == MAX_ZENI,
        })
    }

    /// A frame of the shop: the joypad `pad` the game gets, changed while the counter is open, and the units the host has
    /// to trade now that the original has traded one. `offer` is what the entry under the cursor offers, `shop` whether
    /// the HD shop is up.
    pub(super) fn frame(
        &mut self,
        shop: bool,
        wram: &[u8],
        pad: &mut Joypad,
        offer: impl FnOnce() -> Option<Offer>,
    ) -> Option<Deal> {
        let live = *pad;
        let before = std::mem::replace(&mut self.before, live);
        self.swallow &= live.a || live.b;
        if self.swallow && self.phase == Phase::Closed {
            (pad.a, pad.b) = (false, false);
        }
        if !shop {
            self.phase = Phase::Closed;
            return None;
        }
        match self.phase {
            Phase::Closed => {
                if live.a
                    && !before.a
                    && let Some(offer) = offer()
                {
                    (self.phase, self.swallow) = (Phase::Open { offer, count: 1 }, true);
                    *pad = Joypad::default();
                }
                None
            }
            Phase::Open { offer, count } => {
                *pad = Joypad::default();
                if live.b && !before.b {
                    (self.phase, self.swallow) = (Phase::Closed, true);
                } else if live.a && !before.a {
                    pad.a = true;
                    (self.phase, self.swallow) = (Phase::Asked { offer, count, frames: 0 }, true);
                } else {
                    let count = self.moved(count, offer.max, before, live);
                    self.phase = Phase::Open { offer, count };
                }
                None
            }
            Phase::Asked { offer, count, frames } => {
                *pad = Joypad::default();
                let step = read(wram, d::SHOP_STEP);
                let (list, made) = match offer.trade {
                    Trade::Sell => (SELL_LIST, SOLD.contains(&step)),
                    Trade::Buy => (BUY_LIST, BOUGHT.contains(&step)),
                };
                if step == list && frames < ANSWER {
                    pad.a = frames + 1 < HOLD;
                    self.phase = Phase::Asked { offer, count, frames: frames + 1 };
                    return None;
                }
                self.phase = Phase::Closed;
                let Offer { trade, row, object, .. } = offer;
                let zeni = offer.moves(count);
                (made && count > 1).then_some(Deal { trade, row, object, more: count - 1, zeni })
            }
        }
    }

    /// `count` as the directions of `live` change it: Left and Right by one, past an end to the other one, Up and Down by
    /// ten. One held goes on to the end and stops there.
    fn moved(&mut self, count: u16, max: u16, before: Joypad, live: Joypad) -> u16 {
        let directions = |pad: Joypad| [pad.left, pad.right, pad.down, pad.up];
        let (now, was) = (directions(live), directions(before));
        let fresh = now != was;
        self.held = if fresh { 0 } else { self.held.saturating_add(1) };
        if self.held > REPEAT_AFTER {
            self.held -= REPEAT_EVERY;
        } else if !fresh {
            return count;
        }
        match now {
            [true, false, _, _] if count == 1 && fresh => max,
            [false, true, _, _] if count == max && fresh => 1,
            [true, false, _, _] => count.saturating_sub(1).max(1),
            [false, true, _, _] => (count + 1).min(max),
            [_, _, true, false] => count.saturating_sub(LEAP).max(1),
            [_, _, false, true] => (count + LEAP).min(max),
            _ => count,
        }
    }
}

/// The writes of `deal` besides the bag's: the money, and the figure the original's message is about to say, which is the
/// whole trade's. `wram` is the one the original left after its own unit: its `shop_price` is the price it used.
pub(super) fn settle(wram: &[u8], labels: &Labels, deal: Deal) -> Vec<HostEvent> {
    let price = u32::from(read(wram, d::SHOP_PRICE));
    let zeni = word(wram, d::ZENI);
    let more = u32::from(deal.more);
    let zeni = match deal.trade {
        Trade::Sell => {
            let usual = labels.objects.get(usize::from(deal.object)).and_then(|label| label.price);
            let unit = price + usual.map_or(0, |usual| sale_extra(wram, usual));
            (zeni + unit * more).min(MAX_ZENI)
        }
        Trade::Buy => zeni.saturating_sub(price * more),
    };
    let said = deal.zeni.to_string();
    let digits = said.bytes().map(|digit| 0x80 + (digit - b'0')).chain([0xFF]);
    vec![
        HostEvent::Wram { address: d::ZENI, bytes: (zeni as u16).to_le_bytes().to_vec() },
        HostEvent::Wram { address: d::MESSAGE_NUMBER_SLOTS, bytes: digits.collect() },
        HostEvent::App { tag: TRADE_TAG, payload: deal.payload() },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFFER: Offer =
        Offer { trade: Trade::Sell, row: 1, object: 4, max: 25, unit: 10, zeni: 100 };

    fn pad(buttons: &str) -> Joypad {
        let mut pad = Joypad::default();
        for button in buttons.chars() {
            match button {
                'a' => pad.a = true,
                'b' => pad.b = true,
                'u' => pad.up = true,
                'd' => pad.down = true,
                'l' => pad.left = true,
                _ => pad.right = true,
            }
        }
        pad
    }

    /// A shop at the step `step` of its machine.
    fn wram(step: u8) -> Vec<u8> {
        let mut wram = vec![0; 0x2_0000];
        wram[(d::SHOP_STEP - 0x7E_0000) as usize] = step;
        wram
    }

    /// Frames with the buttons of `live` one after the other (`.` for none): what the game gets, and the deal.
    fn play(counter: &mut Counter, step: u8, live: &str, offer: Option<Offer>) -> Option<Deal> {
        let wram = wram(step);
        let mut deal = None;
        for button in live.chars() {
            let mut given = pad(button.to_string().trim_matches('.'));
            deal = deal.or(counter.frame(true, &wram, &mut given, || offer));
            if counter.view().is_some() && !matches!(counter.phase, Phase::Asked { .. }) {
                assert_eq!(given, Joypad::default(), "nothing reaches the game");
            }
        }
        deal
    }

    fn units(counter: &Counter) -> Option<u16> {
        counter.view().map(|count| count.units)
    }

    #[test]
    fn an_entry_with_one_unit_to_trade_gets_the_a_as_it_is() {
        let mut counter = Counter::default();
        let mut given = pad("a");
        assert_eq!(counter.frame(true, &wram(SELL_LIST), &mut given, || None), None);
        assert_eq!((given, counter.view()), (pad("a"), None));
    }

    #[test]
    fn the_directions_change_the_units_by_one_and_by_ten() {
        let mut counter = Counter::default();
        play(&mut counter, SELL_LIST, "a", Some(OFFER));
        assert_eq!(units(&counter), Some(1), "one at first");
        for (keys, left) in [
            ("r.r", 3),
            (".u", 13),
            (".u", 23),
            (".u", 25),
            (".r", 1),
            (".l", 25),
            (".d", 15),
            (".l", 14),
            (".d.d", 1),
        ] {
            play(&mut counter, SELL_LIST, keys, None);
            assert_eq!(units(&counter), Some(left), "{keys}");
        }
        // Held, it goes on to the end and stays there
        play(&mut counter, SELL_LIST, ".", None);
        play(&mut counter, SELL_LIST, &"r".repeat(200), None);
        assert_eq!(units(&counter), Some(25));
    }

    #[test]
    fn b_closes_the_counter_and_the_game_never_gets_it() {
        let mut counter = Counter::default();
        play(&mut counter, SELL_LIST, "a..b", Some(OFFER));
        assert_eq!(counter.view(), None);
        let mut given = pad("b");
        counter.frame(true, &wram(SELL_LIST), &mut given, || Some(OFFER));
        assert_eq!(given, Joypad::default(), "the B still held");
        play(&mut counter, SELL_LIST, ".", None);
        let mut given = pad("b");
        counter.frame(true, &wram(SELL_LIST), &mut given, || Some(OFFER));
        assert_eq!(given, pad("b"), "the next one leaves the list");
    }

    #[test]
    fn the_other_units_follow_the_one_the_original_traded() {
        let mut counter = Counter::default();
        play(&mut counter, SELL_LIST, "a.r.r.", Some(OFFER));
        let mut given = pad("a");
        assert_eq!(counter.frame(true, &wram(SELL_LIST), &mut given, || None), None);
        assert_eq!(given, pad("a"), "the original gets the A");
        let deal = play(&mut counter, *SOLD.end(), "a", None).expect("two more");
        assert_eq!((deal.more, deal.row, deal.object, deal.zeni), (2, 1, 4, 30));
        assert_eq!(counter.view(), None);
        let payload = deal.payload();
        assert_eq!(Deal::from_payload(&payload), Ok(Deal { zeni: 0, ..deal }));
        assert!(Deal::from_payload(&payload[1..]).is_err());
    }

    #[test]
    fn a_trade_the_original_refuses_or_never_takes_trades_nothing() {
        // Step 0: the refusal of a sale; the list's own: no answer
        for step in [0, SELL_LIST] {
            let mut counter = Counter::default();
            play(&mut counter, SELL_LIST, "a.r.a", Some(OFFER));
            assert_eq!(play(&mut counter, step, &".".repeat(60), None), None);
            assert_eq!(counter.view(), None, "step {step}");
        }
    }

    #[test]
    fn the_money_is_told_as_far_as_the_game_holds_it() {
        let rich = Offer { zeni: 980, ..OFFER };
        let mut counter = Counter::default();
        play(&mut counter, SELL_LIST, "a.r.r", Some(rich));
        let count = counter.view().expect("open");
        assert_eq!((count.zeni, count.after, count.full), (19, 999, true));
        let buys = Offer { trade: Trade::Buy, ..OFFER };
        let mut counter = Counter::default();
        play(&mut counter, BUY_LIST, "a.r.r", Some(buys));
        let count = counter.view().expect("open");
        assert_eq!((count.zeni, count.after, count.full), (30, 70, false));
    }
}
