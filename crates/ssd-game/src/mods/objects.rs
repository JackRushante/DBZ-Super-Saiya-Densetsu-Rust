//! The new objects of the data packs (`[[object]]`, ids 40 to 127; `docs/re/data/menus.md`, "The item list"): the
//! redirectors that give the game a pack object's name, attribute byte, price, effect and picture. The help of the Item
//! screen is a string, which [`super::families`] redirects. Each declines for an id without an overlay, so a run without
//! the objects is the original's. Every key is a `Patch` that costs nothing of its own (see [`super`]).
//!
//! **The effect.** An object runs the effect of an original object, its model (`effect_like`). The game does not only pick
//! the routine by the id (`01:DC18`): the routines, and the Item screen's steps around them, compare the id with those of
//! the objects that act differently. So at every such place the id the game has just loaded is replaced, in the
//! accumulator only, by the model. The id in use (`$0D7C`) and the entry of the list stay the object's own: its name, price,
//! help and picture are its own, and the use removes its own entry.
//!
//! **The defence effect** (`effect = "defence"`) is the engine's own. Its model is object 5, the battle power boost of one
//! member: the game picks the member and shows the use as for it, and the boost's first step is replaced by the raise of
//! the member's defence factor (`+17`, up to 255). The boost's mark on the member and its refusal of a member already
//! boosted are of that step, so they do not happen. The factor holds until the next battle's start (`06:E8EE`) copies each
//! unit's into its record again.
//!
//! **Keys.** From the listing; M is 8-bit and X 16-bit at each unless marked, `D = 0`:
//! - `01:C52C` (M16): the name (`01:C517`). `A` is the pointer, `Y` 2 x the id.
//! - `01:D15F` (M16): a name a message writes. `A` is the pointer, `$00` still the table's address, `Y` 2 x the id, doubled
//!   in 8 bits (so an id is at most 127). The table is the objects', the units' or the attacks', and the wrapper serves
//!   all three: a pack's new id is past the end of its table, and the name's copy takes its length from what it finds
//!   there, so it would run over the buffer into the state of the scene in progress. In a Remastered run it also gives
//!   Nail and Emi their own names ([`guest_name_address`]).
//! - `01:D0F5`, `01:D103`, `01:D111`: the index of a name slot, doubled in 8 bits, about to go into `Y`. A pack's unit from
//!   128 up gets the whole doubled id back, so [`SLOT_NAME_KEY`] names it and not the unit 128 below.
//! - `01:C55C` and `01:C694`: the attribute byte in `A`, about to go into the list's entry; `X` is the id.
//! - `01:CAE4`, `03:A79B`, `03:A937`: the price in `A` (the Item screen's box, the shop's sale and purchase).
//! - `01:DF13` (M8 X16): the first step of the boost's effect (`01:DF03`).
//! - the [`BEHAVIOUR_KEYS`]: the id in `A`, loaded from `$0D7C` (`01:8C29`: from the list's entry).
//! - `01:C9EB`: the picture's pointer is in `$0D77..$0D79`; `X` is 3 x the id. The derived record holds the picture in both
//!   of its halves, so the half the game reads for the id does not matter.
//! - `01:C8FD`: the load of an object's palette (`$04` the id, `$00` the pointer). `01:C885` forces bank `$09`, so a pack
//!   palette is loaded by entering it past that store: its `RTL` returns as the original's `JSL` and `RTL` do.

use super::redirect::overlay;
use crate::data as d;
use ssd_mod::Family;
use ssd_mod::tables::{
    ATTACK_NAME_AT, OBJECT_DEFENCE_AT, OBJECT_LIKE_AT, OBJECT_NAME_AT, OBJECT_PRICE_AT,
};
use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, ReturnKind, RoutineFn};

pub(super) const NAME_KEY: u32 = 0x01_C52C;
pub(super) const SLOT_NAME_KEY: u32 = 0x01_D15F;
/// The `TAY` of each of a message's three name slots, after the index was doubled.
pub(super) const SLOT_INDEX_KEYS: [u32; 3] = [0x01_D0F5, 0x01_D103, 0x01_D111];
pub(super) const ATTRIBUTE_LIST_KEY: u32 = 0x01_C55C;
pub(super) const ATTRIBUTE_ADD_KEY: u32 = 0x01_C694;
pub(super) const PRICE_BOX_KEY: u32 = 0x01_CAE4;
pub(super) const PRICE_SALE_KEY: u32 = 0x03_A79B;
pub(super) const PRICE_BUY_KEY: u32 = 0x03_A937;
pub(super) const PICTURE_KEY: u32 = 0x01_C9EB;
pub(super) const PALETTE_KEY: u32 = 0x01_C8FD;
pub(super) const DEFENCE_KEY: u32 = 0x01_DF13;

/// The places where the game acts by the id of the object in use: the instruction after each load of it.
pub(super) const BEHAVIOUR_KEYS: [u32; 18] = [
    0x01_8B7A, // the use's picture step: `CMP #$17`, ...
    0x01_8BED, // the use: `CMP #$16`, ...
    0x01_8C29, // the use: `CMP #$19`, the id of the list's entry
    0x01_8C66, // the use: Launch's `CMP #$09`
    0x01_8D11, // the choice of a member: `CMP #$0E`
    0x01_8E23, // the choice of a card: `CMP #$0F`, ...
    0x01_8F23, // the step after the message, by the attributes of the id
    0x01_A75A, // `CMP #$1D`
    0x01_AB6C, // the use on a target: `CMP #$10`, ...
    0x01_DBE7, // the effect's frame: the helpers by the attributes of the id
    0x01_DC18, // the effect's frame: the routine of the id
    0x01_DC95, // the heals: `CMP #$0E`, the whole party
    0x01_DF2C, // the battle power boosts: `CMP #$05`
    0x01_DF51, // the same
    0x01_EE05, // the second table of routines by id
    0x01_F1A9, // the refusal of a target: `CMP #$0E`
    0x01_F289, // the choices of a card, by the id
    0x03_D860, // `CMP #$13`
];

/// The `RTL` that ends the first step of the boost, after it moved the effect to its second step.
const BOOST_STEP_END: u32 = 0x01_DF8A;
/// With `D = 0` and `DB = 0`: the effect's step and the offset of its target's record in the party records.
const EFFECT_STEP: u32 = 0x7E_073C;
const EFFECT_TARGET: u32 = 0x7E_0748;
/// The boost's step that waits before the common end, which removes the entry (the second step, passed over, counts the
/// new battle power up).
const WAIT_STEP: u8 = 2;
/// The defence factor in the party record 0.
const PARTY_DEFENCE: u32 = 0x7E_0B17;
/// The table of the objects' names (`object_name_pointers`), in bank `$02`: what `$00` holds at [`SLOT_NAME_KEY`] when the
/// name a message writes is an object's.
pub(super) const NAME_TABLE: u16 = 0xB0D9;
/// The same for a unit's name (`unit_name_pointers`) and an attack's (`attack_name_pointers`).
pub(super) const UNIT_NAME_TABLE: u16 = 0xACE8;
pub(super) const ATTACK_NAME_TABLE: u16 = 0xAEA6;
/// The length of a face's and an object's row of the picture pointers: `X` is the id times this.
const PICTURE_ROW: u16 = 3;
/// The palette's length: the record follows it in [`Family::ObjectPortrait`].
const PALETTE_LEN: u32 = 32;
/// `01:C889`: `01:C885` past its store of bank `$09`.
const PALETTE_COPY: u32 = 0x01_C889;
/// With `D = 0`: the 24-bit pointer at `$00..$02`, and the index of a palette load at `$04`.
const POINTER: u32 = 0x7E_0000;
const POINTER_BANK: u32 = 0x7E_0002;
const PALETTE_INDEX: u32 = 0x7E_0004;
/// The picture's pointer (`$0D77` the word, `$0D79` the bank).
const PICTURE_POINTER: u32 = 0x7E_0D77;
const PICTURE_BANK: u32 = 0x7E_0D79;

/// The pack's item of object `id`, if the image gives it.
fn row(ctx: &Ctx<'_>, id: u16) -> Option<u32> {
    overlay(ctx, Family::Object, id)
}

/// The price of object `id` when a pack gives it (`$FF`: none).
pub(crate) fn price(ctx: &Ctx<'_>, id: u8) -> Option<u8> {
    row(ctx, u16::from(id)).map(|at| ctx.peek8(at + OBJECT_PRICE_AT))
}

/// The attribute byte of object `id` when a pack gives it (the first byte of its row).
pub(crate) fn attribute_byte(ctx: &Ctx<'_>, id: u16) -> Option<u8> {
    row(ctx, id).map(|at| ctx.peek8(at))
}

/// Sends the pointer in `A` and `$02` to the name of the object `Y / 2`, when a pack gives it.
fn name(ctx: &mut Ctx<'_>) {
    if let Some(at) = row(ctx, ctx.y() / 2) {
        send_pointer(ctx, at + OBJECT_NAME_AT);
    }
}

/// Sends the pointer in `A` and `$02` to `address`.
fn send_pointer(ctx: &mut Ctx<'_>, address: u32) {
    ctx.set_a((address & 0xFFFF) as u16);
    ctx.write8(POINTER_BANK, (address >> 16) as u8);
}

fn name_wrapper(ctx: &mut Ctx<'_>) {
    name(ctx);
    ctx.resume_at(NAME_KEY);
}

/// The address of the name a pack gives the id `id` of the name table at `table`, `overlay` being the image's.
pub(super) fn slot_name_address(
    table: u16,
    id: u16,
    overlay: impl Fn(Family, u16) -> Option<u32>,
) -> Option<u32> {
    let (family, at) = match table {
        NAME_TABLE => (Family::Object, OBJECT_NAME_AT),
        UNIT_NAME_TABLE => (Family::UnitName, 0),
        ATTACK_NAME_TABLE => (Family::Attack, ATTACK_NAME_AT),
        _ => return None,
    };
    overlay(family, id).map(|item| item + at)
}

/// Nail's unit in the party, which the original's unit names call Chiaotzu, and the unit whose name is Nail.
const NAIL: u16 = 0x22;
const NAIL_NAMED: u16 = 0x67;
/// The unit of the guest Emi (Dende's brother), which the unit names call Tsumuri, and his character id, whose name in
/// `string_pointers` is his own.
const EMI: u16 = 0x54;
const EMI_CHARACTER: u16 = 12;

/// The right name of a guest of Namek whom the original's unit names call by another's (`table` and `id` as for
/// [`slot_name_address`]), in a Remastered run.
pub(super) fn guest_name_address(ctx: &Ctx<'_>, table: u16, id: u16) -> Option<u32> {
    if table != UNIT_NAME_TABLE {
        return None;
    }
    let entry = match id {
        NAIL => d::UNIT_NAME_POINTERS + 2 * u32::from(NAIL_NAMED),
        EMI => d::STRING_POINTERS + 2 * u32::from(EMI_CHARACTER),
        _ => return None,
    };
    crate::cheats::remastered(ctx).then(|| entry & 0xFF_0000 | u32::from(ctx.peek16(entry)))
}

fn slot_name_wrapper(ctx: &mut Ctx<'_>) {
    let (table, id) = (ctx.peek16(POINTER), ctx.y() / 2);
    let found = slot_name_address(table, id, |family, id| overlay(ctx, family, id))
        .or_else(|| guest_name_address(ctx, table, id));
    if let Some(address) = found {
        send_pointer(ctx, address);
    }
    ctx.resume_at(SLOT_NAME_KEY);
}

/// The type of a name slot that holds a unit (bit 7 of its second byte).
const UNIT_SLOT: u8 = 0x80;
/// `message_name_slots`: the index and the type of each of the three slots.
const NAME_SLOTS: u32 = 0x7E_1640;

/// The doubled index of a slot the game's 8-bit doubling would cut: a pack's unit from 128 up.
fn wide_slot_index(
    index: u8,
    kind: u8,
    overlay: impl Fn(Family, u16) -> Option<u32>,
) -> Option<u16> {
    let id = u16::from(index);
    (kind & UNIT_SLOT != 0 && index >= 128 && overlay(Family::UnitName, id).is_some())
        .then_some(id * 2)
}

fn slot_index(ctx: &mut Ctx<'_>, slot: usize) {
    let at = NAME_SLOTS + 2 * slot as u32;
    let wide =
        wide_slot_index(ctx.peek8(at), ctx.peek8(at + 1), |family, id| overlay(ctx, family, id));
    if let Some(index) = wide {
        ctx.set_a(index);
    }
    ctx.resume_at(SLOT_INDEX_KEYS[slot]);
}

fn slot_index_0_wrapper(ctx: &mut Ctx<'_>) {
    slot_index(ctx, 0);
}

fn slot_index_1_wrapper(ctx: &mut Ctx<'_>) {
    slot_index(ctx, 1);
}

fn slot_index_2_wrapper(ctx: &mut Ctx<'_>) {
    slot_index(ctx, 2);
}

/// The attribute byte of the object `X`.
fn attribute(ctx: &mut Ctx<'_>, key: u32) {
    if let Some(attributes) = attribute_byte(ctx, ctx.x()) {
        ctx.set_al(attributes);
    }
    ctx.resume_at(key);
}

fn attribute_list_wrapper(ctx: &mut Ctx<'_>) {
    attribute(ctx, ATTRIBUTE_LIST_KEY);
}

fn attribute_add_wrapper(ctx: &mut Ctx<'_>) {
    attribute(ctx, ATTRIBUTE_ADD_KEY);
}

/// The price of the object in use: the pack shop's, when one runs and lists it, else the pack object's own.
fn priced(ctx: &mut Ctx<'_>, key: u32) {
    let id = ctx.peek8(d::MENU_ITEM_ID);
    if let Some(price) = super::shops::price(ctx, id).or_else(|| price(ctx, id)) {
        ctx.set_al(price);
    }
    ctx.resume_at(key);
}

fn price_box_wrapper(ctx: &mut Ctx<'_>) {
    priced(ctx, PRICE_BOX_KEY);
}

fn price_sale_wrapper(ctx: &mut Ctx<'_>) {
    priced(ctx, PRICE_SALE_KEY);
}

fn price_buy_wrapper(ctx: &mut Ctx<'_>) {
    priced(ctx, PRICE_BUY_KEY);
}

/// The first step of the boost, for a defence object in use: the raise in place of the boost.
fn defence_wrapper(ctx: &mut Ctx<'_>) {
    let object = row(ctx, u16::from(ctx.peek8(d::MENU_ITEM_ID)));
    let amount = object.map_or(0, |at| ctx.peek8(at + OBJECT_DEFENCE_AT));
    if amount == 0 {
        ctx.resume_at(DEFENCE_KEY);
        return;
    }
    let factor = PARTY_DEFENCE + u32::from(ctx.peek16(EFFECT_TARGET));
    let raised = ctx.read8(factor).saturating_add(amount);
    ctx.write8(factor, raised);
    ctx.write8(EFFECT_STEP, WAIT_STEP);
    ctx.resume_at(BOOST_STEP_END);
}

/// The id in `A` replaced by its model ([`BEHAVIOUR_KEYS`]); one wrapper serves them all, by the key it runs at.
fn behaviour<const KEY: usize>(ctx: &mut Ctx<'_>) {
    if let Some(at) = row(ctx, u16::from(ctx.al())) {
        let model = ctx.peek8(at + OBJECT_LIKE_AT);
        ctx.set_al(model);
    }
    ctx.resume_at(BEHAVIOUR_KEYS[KEY]);
}

/// The wrappers of [`BEHAVIOUR_KEYS`], in its order.
const BEHAVIOURS: [RoutineFn; BEHAVIOUR_KEYS.len()] = [
    behaviour::<0>,
    behaviour::<1>,
    behaviour::<2>,
    behaviour::<3>,
    behaviour::<4>,
    behaviour::<5>,
    behaviour::<6>,
    behaviour::<7>,
    behaviour::<8>,
    behaviour::<9>,
    behaviour::<10>,
    behaviour::<11>,
    behaviour::<12>,
    behaviour::<13>,
    behaviour::<14>,
    behaviour::<15>,
    behaviour::<16>,
    behaviour::<17>,
];

fn picture_wrapper(ctx: &mut Ctx<'_>) {
    if let Some(slot) = overlay(ctx, Family::ObjectPortrait, ctx.x() / PICTURE_ROW) {
        let record = slot + PALETTE_LEN;
        ctx.write8(PICTURE_POINTER, (record & 0xFF) as u8);
        ctx.write8(PICTURE_POINTER + 1, ((record >> 8) & 0xFF) as u8);
        ctx.write8(PICTURE_BANK, (record >> 16) as u8);
    }
    ctx.resume_at(PICTURE_KEY);
}

fn palette_wrapper(ctx: &mut Ctx<'_>) {
    let id = u16::from(ctx.peek8(PALETTE_INDEX));
    let Some(palette) = overlay(ctx, Family::ObjectPortrait, id) else {
        ctx.resume_at(PALETTE_KEY);
        return;
    };
    ctx.write8(POINTER, (palette & 0xFF) as u8);
    ctx.write8(POINTER + 1, ((palette >> 8) & 0xFF) as u8);
    ctx.write8(POINTER_BANK, (palette >> 16) as u8);
    ctx.resume_at(PALETTE_COPY);
}

/// The hooks of the pack objects. The behaviour hooks are named after their address.
pub(super) fn hook_entries() -> Vec<HookEntry> {
    let patch = |name: String, key: u32, func: RoutineFn| HookEntry {
        name,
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
    let named: [(&str, u32, RoutineFn); 13] = [
        ("mod_object_name", NAME_KEY, name_wrapper),
        ("mod_object_slot_name", SLOT_NAME_KEY, slot_name_wrapper),
        ("mod_name_slot_index_0", SLOT_INDEX_KEYS[0], slot_index_0_wrapper),
        ("mod_name_slot_index_1", SLOT_INDEX_KEYS[1], slot_index_1_wrapper),
        ("mod_name_slot_index_2", SLOT_INDEX_KEYS[2], slot_index_2_wrapper),
        ("mod_object_attribute_list", ATTRIBUTE_LIST_KEY, attribute_list_wrapper),
        ("mod_object_attribute_add", ATTRIBUTE_ADD_KEY, attribute_add_wrapper),
        ("mod_object_price_box", PRICE_BOX_KEY, price_box_wrapper),
        ("mod_object_price_sale", PRICE_SALE_KEY, price_sale_wrapper),
        ("mod_object_price_buy", PRICE_BUY_KEY, price_buy_wrapper),
        ("mod_object_picture", PICTURE_KEY, picture_wrapper),
        ("mod_object_palette", PALETTE_KEY, palette_wrapper),
        ("mod_object_defence", DEFENCE_KEY, defence_wrapper),
    ];
    let mut entries: Vec<HookEntry> =
        named.into_iter().map(|(name, key, func)| patch(name.to_owned(), key, func)).collect();
    entries.extend(
        BEHAVIOUR_KEYS
            .into_iter()
            .zip(BEHAVIOURS)
            .map(|(key, func)| patch(format!("mod_object_like_{key:06x}"), key, func)),
    );
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name a message writes comes from one of three tables, and a pack's new ids are past the end of each: read there,
    /// the pointer is garbage and the copy runs over the message's buffer into the scene's state.
    #[test]
    fn a_name_a_message_writes_is_the_packs_for_an_object_a_unit_and_an_attack() {
        let overlay = |family: Family, id: u16| match (family, id) {
            (Family::Object, 40) => Some(0x20_9000),
            (Family::UnitName, 107) => Some(0x20_9100),
            (Family::Attack, 72) => Some(0x20_9200),
            _ => None,
        };
        let name = |table, id| slot_name_address(table, id, overlay);
        assert_eq!(name(NAME_TABLE, 40), Some(0x20_9000 + OBJECT_NAME_AT));
        assert_eq!(name(UNIT_NAME_TABLE, 107), Some(0x20_9100));
        assert_eq!(name(ATTACK_NAME_TABLE, 72), Some(0x20_9200 + ATTACK_NAME_AT));
        assert_eq!(name(UNIT_NAME_TABLE, 40), None, "an id is looked up in its own family");
        assert_eq!(name(0xB204, 40), None, "the fourth table is not a pack's");
    }

    /// The game doubles a slot's index in 8 bits, so a unit from 128 up would be named as the unit 128 below it.
    #[test]
    fn a_message_keeps_the_whole_id_of_a_packs_unit_from_128_up() {
        let overlay = |family: Family, id: u16| {
            (family == Family::UnitName && (id == 127 || id == 131)).then_some(0x20_9100)
        };
        assert_eq!(wide_slot_index(131, 0x80, overlay), Some(262));
        assert_eq!(wide_slot_index(127, 0x80, overlay), None, "the game's own doubling holds it");
        assert_eq!(wide_slot_index(131, 0x40, overlay), None, "an object's slot");
        assert_eq!(wide_slot_index(130, 0x80, overlay), None, "a unit no pack gives");
    }

    #[test]
    fn each_behaviour_key_has_its_own_entry_and_no_key_is_twice() {
        let entries = hook_entries();
        let mut keys: Vec<u32> = entries.iter().map(|entry| entry.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), 13 + BEHAVIOUR_KEYS.len());
        for key in BEHAVIOUR_KEYS {
            let name = format!("mod_object_like_{key:06x}");
            assert!(entries.iter().any(|entry| entry.key == key && entry.name == name), "{name}");
        }
    }
}
