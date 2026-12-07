//! The shops of a pack (`docs/mods/shops.md`): a `[[shop]]` table of a triggers file makes one object of a pack map a
//! shopkeeper. The original's own shop runs on the pack map, with the pack's stock and prices. The set's shops are one data
//! item of the image (`ssd_mod::shop`, `Family::Triggers` slot 2), read through the machine's bus.
//!
//! **How the original's shop works** (`docs/re/data/menus.md`, "The shop"). A shopkeeper's talk starts message `$1B`: the money
//! window, the greeting with the BUY and SELL choice, then the handler `E009` (`01:D607`) that waits for the choice. BUY
//! builds the stock from the place's list (`03:97C5`) and starts the shop's machine (`03:A3B0`, run by the field's frame
//! handler while `shop_mode` has bit 7 set) at its Buy list. SELL copies the bag to the stock (`01:D62C`) and starts it at
//! its Sell list. The machine reads the price of the object in use in three places (`01:CAE4` the box, `03:A79B` the sale,
//! `03:A937` the purchase) and refuses a Sell entry whose attribute byte, in the stock copy, has bit 2 (`03:A760`).
//! The menu keeper rewrites the stock copy after a sale (`Keeper::sync_shop`), so a mark written into the copy would not
//! last: the refusal is made where the original reads it.
//!
//! **What the pack changes.**
//! - **The talk** (`talk`): a shopkeeper's talk keeps the original's message `$1B` and remembers which shop it is in the
//!   shop block ([`BLOCK_AT`]).
//! - **The stock** (`03:97C5`): with a shop remembered and the party on that shop's map, the Buy list is the shop's `sells`,
//!   in the order the file gives them. Anywhere else the original's lookup by the landing spot runs.
//! - **The bag** (`01:D640`, the line after the copy, and `03:A764`, the test of the entry under the cursor): the Sell list is
//!   the bag as the original shows it. The entry the cursor is on is sold, at the shop's price when the shop `buys` it and else
//!   at the original's; it is refused, with the original's own message, only when no price is known for it (0, or a pack
//!   object's `$FF`): the attribute byte the test reads has bit 2 set for it.
//! - **The prices** ([`price`], called by the three price hooks of [`super::objects`]): while the shop runs, the Buy list's
//!   box and the purchase read the `sells` price, the Sell list's box and the sale the `buys` price.
//!
//! **The shop block** is in the mod state block ([`super::state`], `+0xE0`): the marker `SSDs`, the number of the shop from 1
//! (0 for none), and the list the shop is on (1 Buy, 2 Sell, 0 before the choice). Its own marker, valid whether or not the
//! block is live; not saved (a shop is a modal screen).

use super::maps;
use super::redirect::overlay;
use super::scene_ext::{Bus, Cpu};
use crate::data as d;
use ssd_mod::Family;
use ssd_mod::shop::{Entry, HEADER_LEN, NO_PORTRAIT, Shop};
use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, ReturnKind, RoutineFn};

/// The slot of the shops in `Family::Triggers`.
const SLOT: u16 = 2;
/// `03:97C5`: the stock builder (`JSL` from the Buy choice, `RTL`).
pub(super) const STOCK_KEY: u32 = 0x03_97C5;
/// `01:D640`: the `LDA item_count` after the copy of the bag to the stock, in the Sell choice.
pub(super) const SELL_KEY: u32 = 0x01_D640;
/// `03:A764`: the `AND #$04` on the attribute byte of the Sell entry under the cursor; `X` is twice its row.
pub(super) const REFUSE_KEY: u32 = 0x03_A764;
/// `03:9BC8`: the reach test of a talk across a counter (field attribute `$44`), after the original moved the leader 16
/// pixels forward (`03:9BE0`); it puts the position back afterwards.
pub(super) const COUNTER_KEY: u32 = 0x03_9BC8;
/// How much farther a pack map's counter lets the talk reach: its counters are drawn deeper than the original's.
const COUNTER_EXTRA: u16 = 16;
/// `$7E:0D59`: the direction of the talk, in its low bits.
const TALK_FACING: u32 = 0x7E_0D59;
/// `$7E:01A2` and `$7E:01A4`: the position the reach is tested from.
const REACH_X: u32 = 0x7E_01A2;
const REACH_Y: u32 = 0x7E_01A4;
/// The message a shopkeeper's talk starts (the original's, `07:83B2`).
pub(super) const SHOP_MESSAGE: u16 = 0x1B;
/// `$07AF`: the shop's mode, bit 7 set while it runs.
const SHOP_MODE: u32 = 0x7E_07AF;
/// `$7E:2220`: the stock (words: the object and its attribute byte) and `$7E:2261` its length.
const STOCK: u32 = 0x7E_2220;
const STOCK_COUNT: u32 = 0x7E_2261;
/// The bit of an attribute byte that the Sell list refuses (`03:A764`).
const NOT_SOLD: u8 = 0x04;
/// The shop block: its marker, its number from 1 and the list it is on.
pub const BLOCK_OFFSET: u32 = 0xE0;
pub const BLOCK_AT: u32 = super::state::BLOCK + BLOCK_OFFSET;
pub const BLOCK_MARK: [u8; 4] = *b"SSDs";
const SHOP_AT: u32 = BLOCK_AT + 4;
const LIST_AT: u32 = BLOCK_AT + 5;
/// The list the shop is on.
const BUYING: u8 = 1;
const SELLING: u8 = 2;

/// The shops of the item at `list`, each with the address of its name in the item (when it gives one).
fn read_set(bus: &impl Bus, list: u32) -> Vec<(Shop, Option<u32>)> {
    let count = bus.read(list);
    let mut at = list + 1;
    let mut shops = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let (sells, buys) = (u32::from(bus.read(at + 2)), u32::from(bus.read(at + 3)));
        let portrait = bus.read(at + 4);
        let name_at = at + HEADER_LEN as u32;
        let name_len = u32::from(bus.read(name_at));
        let pairs_at = name_at + 1 + name_len;
        let pair = |k: u32| Entry {
            object: bus.read(pairs_at + 2 * k),
            price: bus.read(pairs_at + 2 * k + 1),
        };
        let shop = Shop {
            map: bus.read(at),
            object: bus.read(at + 1),
            portrait: (portrait != NO_PORTRAIT).then_some(portrait),
            name: (name_len > 0).then(|| (name_at..pairs_at).map(|a| bus.read(a)).collect()),
            sells: (0..sells).map(pair).collect(),
            buys: (sells..sells + buys).map(pair).collect(),
        };
        shops.push((shop, (name_len > 0).then_some(name_at)));
        at = pairs_at + 2 * (sells + buys);
    }
    shops
}

fn marked(bus: &impl Bus) -> bool {
    BLOCK_MARK.iter().enumerate().all(|(k, &b)| bus.read(BLOCK_AT + k as u32) == b)
}

/// The number of the shop remembered (from 1), 0 when none or the block is not in place.
fn remembered(bus: &impl Bus) -> u8 {
    if marked(bus) { bus.read(SHOP_AT) } else { 0 }
}

/// Remembers shop `number` (from 1) and that no list is chosen yet; the block is put in place first.
fn remember(bus: &mut impl Bus, number: u8) {
    for (k, &byte) in BLOCK_MARK.iter().enumerate() {
        bus.write(BLOCK_AT + k as u32, byte);
    }
    bus.write(SHOP_AT, number);
    bus.write(LIST_AT, 0);
}

/// The shop (from 1) whose shopkeeper is object `object` of the pack map `map`, if the set has one.
fn find(shops: &[(Shop, Option<u32>)], map: u8, object: u8) -> Option<u8> {
    let at = shops.iter().position(|(shop, _)| shop.map == map && shop.object == object)?;
    u8::try_from(at + 1).ok()
}

/// The talk to the object at record `object` of the pack map the party is on: when it is a shopkeeper the shop is remembered
/// and `true` says the talk is the shop's message.
pub(super) fn talk(ctx: &mut Ctx<'_>, map: u8, object: u8) -> bool {
    let Some(list) = overlay(ctx, Family::Triggers, SLOT) else { return false };
    let mut bus = Cpu(ctx);
    let shops = read_set(&bus, list);
    match find(&shops, map, object) {
        Some(number) => {
            remember(&mut bus, number);
            true
        }
        None => false,
    }
}

/// The shop the party is in the shop of: remembered, on its own pack map. `None` for any other place, so the original's shops
/// of the original's towns never see the pack's.
fn current(ctx: &Ctx<'_>) -> Option<Shop> {
    current_entry(ctx).map(|(shop, _)| shop)
}

/// The portrait of the shop's window, when the party is in a pack shop that gives one.
pub(super) fn portrait(ctx: &Ctx<'_>) -> Option<u8> {
    current(ctx)?.portrait
}

/// The address of the shopkeeper's name, when the party is in a pack shop that gives one.
pub(super) fn name_at(ctx: &Ctx<'_>) -> Option<u32> {
    current_entry(ctx)?.1
}

fn current_entry(ctx: &Ctx<'_>) -> Option<(Shop, Option<u32>)> {
    let list = overlay(ctx, Family::Triggers, SLOT)?;
    let number = remembered(&Peek(ctx));
    let map = ctx.peek8(d::MAP_ID);
    if number == 0 || !maps::is_pack(map) {
        return None;
    }
    read_set(&Peek(ctx), list)
        .into_iter()
        .nth(usize::from(number) - 1)
        .filter(|(shop, _)| shop.map == map)
}

/// A shop of a pack as the HD shop reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackShop(Shop);

impl PackShop {
    /// The face of the shop's window, when the shop gives one.
    #[must_use]
    pub fn portrait(&self) -> Option<u8> {
        self.0.portrait
    }

    /// The shopkeeper's name as the game reads it (a length byte, then tiles), when the shop gives one.
    #[must_use]
    pub fn name(&self) -> Option<&[u8]> {
        self.0.name.as_deref()
    }

    /// The price of object `id`: what the shop asks for it, or with `selling` what it pays.
    #[must_use]
    pub fn price(&self, selling: bool, id: u8) -> Option<u8> {
        let list = if selling { &self.0.buys } else { &self.0.sells };
        list.iter().find(|entry| entry.object == id).map(|entry| entry.price)
    }
}

/// The shops of the data item of an image (empty for an empty item).
#[must_use]
pub fn pack_shops(item: &[u8]) -> Vec<PackShop> {
    if item.is_empty() {
        return Vec::new();
    }
    read_set(&Item(item), 0).into_iter().map(|(shop, _)| PackShop(shop)).collect()
}

/// The pack shop the party of work RAM `wram` is in the shop of: remembered, on its own pack map.
#[must_use]
pub fn open_shop<'a>(wram: &[u8], shops: &'a [PackShop]) -> Option<&'a PackShop> {
    let ram = Ram(wram);
    let number = usize::from(remembered(&ram));
    let map = ram.read(d::MAP_ID);
    let shop = shops.get(number.checked_sub(1)?)?;
    (maps::is_pack(map) && shop.0.map == map).then_some(shop)
}

/// A data item as a bus from address 0.
struct Item<'a>(&'a [u8]);

impl Bus for Item<'_> {
    fn read(&self, address: u32) -> u8 {
        self.0.get(address as usize).copied().unwrap_or(0)
    }

    fn write(&mut self, _: u32, _: u8) {}
}

/// A snapshot of work RAM as a bus of its addresses (banks `$7E` and `$7F`).
struct Ram<'a>(&'a [u8]);

impl Bus for Ram<'_> {
    fn read(&self, address: u32) -> u8 {
        let index = address.checked_sub(0x7E_0000).map(|index| index as usize);
        index.and_then(|index| self.0.get(index)).copied().unwrap_or(0)
    }

    fn write(&mut self, _: u32, _: u8) {}
}

/// A read-only bus over a context.
struct Peek<'c, 'a>(&'c Ctx<'a>);

impl Bus for Peek<'_, '_> {
    fn read(&self, address: u32) -> u8 {
        self.0.peek8(address)
    }

    fn write(&mut self, _: u32, _: u8) {}
}

/// The price of object `id` while the pack's shop runs: its `sells` price on the Buy list, its `buys` price on the Sell
/// list. `None` when no pack shop runs (or the shop does not list the object): the game's own price stands.
pub(super) fn price(ctx: &Ctx<'_>, id: u8) -> Option<u8> {
    if ctx.peek8(SHOP_MODE) & 0x80 == 0 {
        return None;
    }
    let shop = current(ctx)?;
    let list = match ctx.peek8(LIST_AT) {
        BUYING => shop.sells,
        SELLING => shop.buys,
        _ => return None,
    };
    list.iter().find(|entry| entry.object == id).map(|entry| entry.price)
}

/// `03:97C5`: the Buy list. For a pack shop the stock is its `sells`; otherwise the original's lookup runs.
fn stock_wrapper(ctx: &mut Ctx<'_>) {
    let Some(shop) = current(ctx) else {
        ctx.resume_at(STOCK_KEY);
        return;
    };
    for (k, entry) in shop.sells.iter().enumerate() {
        ctx.write8(STOCK + 2 * k as u32, entry.object);
        ctx.write8(STOCK + 2 * k as u32 + 1, 0);
    }
    ctx.write8(STOCK_COUNT, shop.sells.len() as u8);
    ctx.write8(LIST_AT, BUYING);
}

/// `01:D640`: the Sell list is the one the prices follow.
fn sell_wrapper(ctx: &mut Ctx<'_>) {
    if current(ctx).is_some() {
        ctx.write8(LIST_AT, SELLING);
    }
    ctx.resume_at(SELL_KEY);
}

/// The first byte of the original's price table (`01:CB8B`, one byte an object): what a shop pays for an object it has no price
/// of its own for.
const PRICES: u32 = 0x01_CB8B;

/// Whether the shop can pay anything for object `id`: the price of the pack's object when it has one, else the original's.
/// An object with no price (0, or a pack object's `$FF`) is nothing a shop buys.
fn has_price(ctx: &Ctx<'_>, id: u8) -> bool {
    let price = super::objects::price(ctx, id).unwrap_or_else(|| ctx.peek8(PRICES + u32::from(id)));
    price != 0 && price != 0xFF
}

/// `03:A764`: the entry under the cursor of the Sell list. A pack shop buys the objects in its `buys` at their price and,
/// like the original's shop, any other object that has a price at the original's. The original refuses an object whose
/// attribute byte has bit 2 (a key of the story) and one that no price is known for, the latter marked here (bit 2 of the
/// attribute byte in `A`), so the original's own message answers.
fn refuse_wrapper(ctx: &mut Ctx<'_>) {
    if let Some(shop) = current(ctx) {
        let object = ctx.peek8(STOCK + u32::from(ctx.x()));
        if !shop.buys.iter().any(|entry| entry.object == object) && !has_price(ctx, object) {
            ctx.set_al(ctx.al() | NOT_SOLD);
        }
    }
    ctx.resume_at(REFUSE_KEY);
}

/// The position `(x, y)` moved [`COUNTER_EXTRA`] pixels in direction `facing` (0 down, 1 up, 2 left, 3 right).
fn past_counter(facing: u8, (x, y): (u16, u16)) -> (u16, u16) {
    match facing & 3 {
        0 => (x, y.wrapping_add(COUNTER_EXTRA)),
        1 => (x, y.wrapping_sub(COUNTER_EXTRA)),
        2 => (x.wrapping_sub(COUNTER_EXTRA), y),
        _ => (x.wrapping_add(COUNTER_EXTRA), y),
    }
}

/// [`COUNTER_KEY`]: on a pack map the talk across a counter reaches one step farther.
fn counter_wrapper(ctx: &mut Ctx<'_>) {
    if maps::is_pack(ctx.peek8(d::MAP_ID)) {
        let word = |ctx: &Ctx<'_>, at: u32| u16::from_le_bytes([ctx.peek8(at), ctx.peek8(at + 1)]);
        let from = (word(ctx, REACH_X), word(ctx, REACH_Y));
        let (x, y) = past_counter(ctx.peek8(TALK_FACING), from);
        for (at, value) in [(REACH_X, x), (REACH_Y, y)] {
            for (k, byte) in (0..).zip(value.to_le_bytes()) {
                ctx.write8(at + k, byte);
            }
        }
    }
    ctx.resume_at(COUNTER_KEY);
}

/// The hooks of the shops. Each declines for a place that is not a pack shop.
pub(super) fn hook_entries() -> Vec<HookEntry> {
    let patch = |name: &str, key: u32, func: RoutineFn| HookEntry {
        name: name.to_owned(),
        key,
        mode: HookMode::Patch,
        action: HookAction::Routine { func, ret: ReturnKind::Rtl },
        entry_m8: None,
        entry_x8: None,
        flags_mask: 0,
        verify_sample: 1,
        cycles: Some(0),
        bound: None,
        budget_frames: None,
    };
    vec![
        patch("mod_shop_stock", STOCK_KEY, stock_wrapper),
        patch("mod_shop_sell", SELL_KEY, sell_wrapper),
        patch("mod_shop_refuse", REFUSE_KEY, refuse_wrapper),
        patch("mod_shop_counter", COUNTER_KEY, counter_wrapper),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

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

    const LIST: u32 = 0x20_9000;

    fn shop(map: u8, object: u8, sells: &[(u8, u8)], buys: &[(u8, u8)]) -> Shop {
        let entries = |pairs: &[(u8, u8)]| {
            pairs.iter().map(|&(object, price)| Entry { object, price }).collect::<Vec<_>>()
        };
        Shop { map, object, portrait: None, name: None, sells: entries(sells), buys: entries(buys) }
    }

    fn load(shops: &[Shop]) -> Memory {
        let mut memory = Memory::default();
        for (k, &byte) in ssd_mod::shop::encode(shops).unwrap().iter().enumerate() {
            memory.write(LIST + k as u32, byte);
        }
        memory
    }

    #[test]
    fn the_records_read_back_what_the_packer_wrote() {
        let shops = [shop(66, 1, &[(40, 30), (1, 80)], &[(50, 5)]), shop(65, 0, &[], &[(50, 6)])];
        let memory = load(&shops);
        let read = read_set(&memory, LIST);
        // The item is sorted by map: the second shop first.
        assert_eq!(read, [(shops[1].clone(), None), (shops[0].clone(), None)]);
    }

    #[test]
    fn a_keepers_portrait_and_name_are_read_with_the_names_address() {
        let mut clerk = shop(66, 1, &[(1, 5)], &[]);
        (clerk.portrait, clerk.name) = (Some(175), Some(vec![2, 7, 8]));
        let memory = load(std::slice::from_ref(&clerk));
        let name_at = LIST + 1 + HEADER_LEN as u32;
        assert_eq!(read_set(&memory, LIST), [(clerk, Some(name_at))]);
    }

    #[test]
    fn a_shopkeeper_is_found_by_its_map_and_its_place_among_the_objects() {
        let shops = [shop(65, 0, &[(1, 5)], &[]), shop(66, 2, &[(1, 5)], &[])];
        let shops = shops.map(|shop| (shop, None));
        assert_eq!(find(&shops, 66, 2), Some(2));
        assert_eq!(find(&shops, 66, 0), None);
        assert_eq!(find(&shops, 65, 2), None);
    }

    #[test]
    fn the_reach_across_a_counter_goes_a_step_farther_the_way_the_leader_faces() {
        assert_eq!(past_counter(0, (200, 300)), (200, 316), "down");
        assert_eq!(past_counter(1, (200, 300)), (200, 284), "up");
        assert_eq!(past_counter(2, (200, 300)), (184, 300), "left");
        assert_eq!(past_counter(3, (200, 300)), (216, 300), "right");
        assert_eq!(past_counter(5, (200, 300)), (200, 284), "only the low bits");
    }

    #[test]
    fn the_block_is_valid_only_with_its_marker_and_the_documented_address() {
        let mut memory = Memory::default();
        memory.write(SHOP_AT, 3);
        assert_eq!(remembered(&memory), 0, "no marker: the random fill of work RAM means nothing");
        remember(&mut memory, 3);
        assert_eq!(remembered(&memory), 3);
        assert_eq!(memory.read(LIST_AT), 0);
        assert_eq!(BLOCK_AT, 0x7F_FBE0);
    }
}
