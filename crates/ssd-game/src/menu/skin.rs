//! HD screens drawn over screens the original keeps in charge of: the shop, the Dragon Radar, Porunga's wishes, the
//! title's menu, the Continue list and its question. Each is recognised in work RAM, drawn from it, and gets no input of
//! its own: the presses go to the game as they are, except that
//!
//! - Left and Right also choose between two answers, which the original sets one under the other;
//! - on the title's menu, which the original confirms with Start, A is Start.
//!
//! A replay records what the game saw, so none of this reaches it.

use super::battle::Windows;
use super::{MenuProbe, keeper::Keeper};
use crate::data as d;
use crate::mods::{PackShop, open_shop};
use ssd_menus::bag::LIST_FULL;
use ssd_menus::screens::battle::battle_screen;
use ssd_menus::screens::shop::{Entry, Message, ShopView, Trade, shop_screen};
use ssd_menus::screens::title::{LoadView, load_screen, title_menu};
use ssd_menus::screens::wishes::{WishView, Wishing, wish_screen};
use ssd_menus::screens::{
    ContinueView, SAVE_SLOTS as SLOTS, SlotState, continue_screen,
    radar::{radar_cover, radar_screen},
};
use ssd_menus::{DrawList, Labels};
use ssd_oracle::Joypad;

/// The message the shop shows, as the host read it from the cartridge (and translated it).
#[derive(Debug, Clone, Default)]
pub struct SkinText {
    /// The page's lines as one sentence.
    pub message: String,
    /// The name of the shopkeeper of a pack shop that gives one.
    pub keeper: Option<String>,
    /// The message is a pack shop's own line, without its answers: shown as it is.
    pub own: bool,
}

/// `$7E:0734`: the cursor of a question, and of the Continue list.
const CHOICE: usize = 0x0734;
/// `$7E:0082`: the cursor of the title's menu (0 the new game, else Continue).
const TITLE_CURSOR: usize = 0x0082;
/// The return address on the stack while the title's menu waits for the player.
const TITLE_MENU_AT: usize = 0x0FFC;
/// `game_mode` of the title (with the mode's init flag), of the Continue list and of its question.
const TITLE_MODE: u8 = 0x87;
const CONTINUE_MODE: u8 = 0x0E;
const LOAD_MODE: u8 = 0x03;
/// `game_mode` of the map, without the init flag it takes once the screen before it has gone.
const MAP_MODE: u8 = 0x00;
const TOWN_MODE: u8 = 0x01;
/// The step of the field and of the menu while "Load game?" waits.
const LOAD_FIELD_STATE: u8 = 0x0E;
const LOAD_STEP: u8 = 2;
/// The step of the field while the original draws the party of the slot, before "Load game?".
const LOAD_DRAWS: u8 = 0x03;
/// The string table of the shop's messages, and its strings.
const SHOP_TABLE: u8 = 2;
const ASK_TRADE: u16 = 0x48;
const ASK_MORE: u16 = 0x4F;
/// The string of a refused sale (`03:A788`), as the message's string number in work RAM holds it.
const SALE_REFUSED: u16 = 0x12D;
const SHOP_STRINGS: [u16; 7] = [ASK_TRADE, 0x49, 0x4A, 0x4C, ASK_MORE, 0x50, 0x81];
/// The Dragon Radar and Porunga's Dragon Balls.
const RADAR: u8 = 0x17;
const PORUNGA: u8 = 0x0F;
/// The item screen, and its step with the Use or Drop choice.
const ITEMS_SCREEN: u8 = 2;
const CHOICE_STEP: u8 = 2;
/// Porunga's wishes made, in the low byte of the object's state word.
const WISH_FLAGS: [u8; 3] = [0x80, 0x40, 0x20];
/// The points a wish takes of the state word's high byte.
const WISH_POINTS: u8 = 50;
/// The radar's wait for its keys (A zooms, B closes). Until it is this value, the original's item window is still up.
const RADAR_STATE: u32 = 0x7E_133E;
const RADAR_WAITS: u8 = 0x83;
/// The bit of an attribute byte that the Sell list refuses.
const NOT_SOLD: u8 = 0x04;
/// `shop_mode` of a shop: running (bit 7), and the machine of its lists in the low six bits. The same byte runs the
/// training room (machine 0) and the drop of an object with a full bag (machine 2), which are not shops.
const SHOP_RUNS: u8 = 0x80;
const MACHINE_BITS: u8 = 0x3F;
const SHOP_MACHINE: u8 = 1;
/// The first interior on Namek among the numbers of `landing_spot` that are shops. The ones before are Baba's, on
/// Earth; in all the others a Namekian stands behind the counter.
const FIRST_NAMEK_SHOP: u8 = 0x17;

/// A screen the original is on that the HD draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Shop,
    Radar,
    Wishes,
    /// The use of the radar or of the Dragon Balls before its effect: the original's item windows are covered.
    Using(u8),
    Title,
    Continue,
    Load,
    /// The battle's menu windows (see `battle`).
    Battle,
}

/// The skins' own state: whether the shop is up, and the A kept from the game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Skins {
    /// The shop was recognised and the field is still held: its windows stay up between its messages.
    shop: bool,
    /// The A that chose on the title, kept from the game until released.
    swallow_a: bool,
    /// The slot list was left for the party of a slot: the original draws it, asks "Load game?", and after a Yes
    /// fades its windows out.
    loading: bool,
    /// The battle's windows in the picture's tile map before the frame: the ones its picture shows.
    pub(super) picture: Windows,
}

fn byte(wram: &[u8], at: usize) -> u8 {
    wram.get(at).copied().unwrap_or(0)
}

fn at(address: u32) -> usize {
    (address - 0x7E_0000) as usize
}

fn read(wram: &[u8], address: u32) -> u8 {
    byte(wram, at(address))
}

fn word(wram: &[u8], address: u32) -> u16 {
    u16::from_le_bytes([read(wram, address), read(wram, address + 1)])
}

/// The title's menu waits for the player.
fn on_title_menu(wram: &[u8]) -> bool {
    read(wram, d::GAME_MODE) == TITLE_MODE
        && matches!(byte(wram, TITLE_MENU_AT), 0x94 | 0x97)
        && wram.get(TITLE_MENU_AT + 1..TITLE_MENU_AT + 4) == Some(&[0xAA, 0x9E, 0x80])
}

fn shop_message(wram: &[u8]) -> bool {
    read(wram, d::MESSAGE_STATE) & 0x80 != 0
        && read(wram, d::MESSAGE_TABLE) == SHOP_TABLE
        && SHOP_STRINGS.contains(&word(wram, d::MESSAGE_STRING))
}

/// The original's shop runs, not another of the machines `shop_mode` starts.
fn shop_runs(wram: &[u8]) -> bool {
    let mode = read(wram, d::SHOP_MODE);
    mode & SHOP_RUNS != 0 && mode & MACHINE_BITS == SHOP_MACHINE
}

/// Who keeps the original's shop the party is in. Its messages all carry Baba's portrait, on Namek too, so the place
/// tells.
fn shopkeeper(wram: &[u8]) -> &'static str {
    if read(wram, d::LANDING_SPOT) < FIRST_NAMEK_SHOP { "Baba" } else { "Namekian" }
}

impl Skins {
    /// The screen of work RAM the HD draws, if any. `lifted`: the curtain is lifted for the original.
    pub(super) fn kind(self, probe: &MenuProbe<'_>, wram: &[u8], lifted: bool) -> Option<Kind> {
        self.screen_kind(probe, wram, lifted).or_else(|| {
            (wram.len() >= 0x2_0000 && Windows::of(wram).and(self.picture).any())
                .then_some(Kind::Battle)
        })
    }

    /// [`Skins::kind`] of the screens other than the battle's windows.
    fn screen_kind(self, probe: &MenuProbe<'_>, wram: &[u8], lifted: bool) -> Option<Kind> {
        if wram.len() < 0x2_0000 {
            return None;
        }
        let mode = read(wram, d::GAME_MODE);
        if on_title_menu(wram) {
            return Some(Kind::Title);
        }
        if mode & 0x7F == CONTINUE_MODE {
            return Some(Kind::Continue);
        }
        // After the first look at a slot the menu's step is no longer the first question's: the list before tells.
        if mode == LOAD_MODE
            && read(wram, d::FIELD_STATE) == LOAD_FIELD_STATE
            && probe.screen() != Some(super::SAVE_SCREEN)
            && (self.loading || probe.step() == Some(LOAD_STEP))
        {
            return Some(Kind::Load);
        }
        // The list stays up while the original draws its own windows for the slot
        if self.loading && mode == LOAD_MODE && read(wram, d::FIELD_STATE) == LOAD_DRAWS {
            return Some(Kind::Continue);
        }
        if self.loading && mode == MAP_MODE && read(wram, d::FIELD_STATE) == LOAD_DRAWS {
            return Some(Kind::Load);
        }
        if read(wram, d::FIELD_STATE) == 0 {
            return None;
        }
        if self.shop && mode == TOWN_MODE {
            return Some(Kind::Shop);
        }
        if mode == TOWN_MODE && (shop_runs(wram) || shop_message(wram)) {
            return Some(Kind::Shop);
        }
        let item = read(wram, d::MENU_ITEM_ID);
        if item != RADAR && item != PORUNGA {
            return None;
        }
        if read(wram, d::EFFECT_PENDING) & 0x80 != 0 {
            return match item {
                RADAR if read(wram, RADAR_STATE) == RADAR_WAITS => Some(Kind::Radar),
                RADAR => Some(Kind::Using(RADAR)),
                _ if probe.in_battle() => Some(Kind::Wishes),
                _ => None,
            };
        }
        (lifted && probe.screen() == Some(ITEMS_SCREEN) && probe.step() == Some(CHOICE_STEP))
            .then_some(Kind::Using(item))
    }

    /// The question of two answers the original waits on: the shop's, or the one before a load.
    fn question(kind: Kind, wram: &[u8]) -> bool {
        match kind {
            Kind::Load => true,
            Kind::Shop => {
                let state = read(wram, d::MESSAGE_STATE);
                // After a trade "Anything else?" waits with the message already down
                matches!(state, 0x90 | 0x91)
                    || (state == 0
                        && word(wram, d::MESSAGE_STRING) == ASK_MORE
                        && matches!(read(wram, d::SHOP_STEP), 4 | 9))
            }
            _ => false,
        }
    }

    /// The list the shop shows.
    fn list(wram: &[u8]) -> Option<Trade> {
        if !shop_runs(wram) {
            return None;
        }
        match read(wram, d::SHOP_STEP) {
            2..=4 => Some(Trade::Sell),
            7..=9 => Some(Trade::Buy),
            _ => None,
        }
    }

    /// The joypad the game gets while a skin is up: `pad` as the player holds it, changed as the module says.
    pub(super) fn input(&mut self, kind: Option<Kind>, wram: &[u8], pad: &mut Joypad) {
        self.shop = kind == Some(Kind::Shop);
        self.loading = matches!(kind, Some(Kind::Continue | Kind::Load));
        self.swallow_a &= pad.a;
        // (the title's A is Start for as long as it is held)
        pad.a &= !(self.swallow_a && kind != Some(Kind::Title));
        let Some(kind) = kind else { return };
        // The A that chose on the title stays from the game until released: the list that follows takes an A at once.
        if kind == Kind::Title && pad.a {
            (pad.start, pad.a, self.swallow_a) = (true, false, true);
        }
        if Self::question(kind, wram) {
            pad.up |= std::mem::take(&mut pad.left);
            pad.down |= std::mem::take(&mut pad.right);
        }
    }
}

/// What a skin's drawing reads besides work RAM.
pub(super) struct Context<'a> {
    pub labels: &'a Labels,
    pub keeper: &'a Keeper,
    pub pack_shops: &'a [PackShop],
    pub text: &'a SkinText,
    /// The slots of the cartridge, and the ones saved with a cheat on.
    pub slots: [SlotState; SLOTS],
    pub marks: [bool; SLOTS],
    /// The picture is the original's 4:3 one.
    pub narrow: bool,
    pub vram: &'a [u16],
}

impl Skins {
    /// The picture of `kind`.
    pub(super) fn draw(
        self,
        kind: Kind,
        probe: &MenuProbe<'_>,
        wram: &[u8],
        context: Context<'_>,
    ) -> DrawList {
        let choice = byte(wram, CHOICE);
        match kind {
            Kind::Battle => battle_screen(&probe.battle_view(
                Windows::of(wram).and(self.picture).and(Windows::shown(wram, context.vram)),
                &context.text.message,
                context.narrow,
            )),
            Kind::Shop => shop_screen(&Self::shop_view(wram, &context)),
            Kind::Radar => radar_screen(),
            Kind::Using(RADAR) => radar_cover(),
            Kind::Using(_) => wish_screen(&WishView {
                state: Wishing::List { cursor: None, made: made(probe, wram).0 },
                left: made(probe, wram).1,
                message: None,
            }),
            Kind::Wishes => wish_screen(&wish_view(probe, wram, context.text)),
            Kind::Title => title_menu(u8::from(byte(wram, TITLE_CURSOR) != 0)),
            Kind::Continue => continue_screen(&ContinueView {
                slots: context.slots,
                badges: context.marks,
                cursor: choice.min(2),
            }),
            Kind::Load => load_screen(&LoadView {
                party: probe.party(),
                zeni: word(wram, d::ZENI),
                choice: choice.min(1),
            }),
        }
    }

    fn shop_view(wram: &[u8], context: &Context<'_>) -> ShopView {
        let pack = open_shop(wram, context.pack_shops);
        let trade = Self::list(wram);
        let count = usize::from(read(wram, d::SHOP_STOCK_COUNT)).min(LIST_FULL);
        let entries: Vec<Entry> = (0..if trade.is_some() { count } else { 0 })
            .map(|row| {
                let object = byte(wram, at(d::SHOP_STOCK) + 2 * row);
                let attribute = byte(wram, at(d::SHOP_STOCK) + 2 * row + 1);
                let label = context.labels.objects.get(usize::from(object));
                let usual = label.and_then(|label| label.price).map(u16::from);
                let selling = trade == Some(Trade::Sell);
                // A pack shop pays its own price for what it lists and the usual one for the rest of the bag, as the original's
                // shop does; an object with no usual price is nothing to sell
                let price = match pack {
                    Some(pack) => pack.price(selling, object).map(u16::from).or(usual),
                    None => usual,
                };
                let refused = selling && (attribute & NOT_SOLD != 0 || price == Some(0));
                Entry {
                    object,
                    name: label.map_or_else(|| "?".to_owned(), |label| label.name.clone()),
                    price: price.filter(|_| !refused),
                    units: selling.then(|| context.keeper.count_at(wram, row).unwrap_or(1)),
                }
            })
            .collect();
        let cursor = usize::from(read(wram, d::MENU_ROW)).min(entries.len().saturating_sub(1));
        let object = entries.get(cursor).map(|entry| entry.object);
        let help = object
            .and_then(|object| context.labels.objects.get(usize::from(object)))
            .map_or_else(Vec::new, |label| label.help.clone());
        let held = object.map_or(0, |object| {
            context.keeper.bag().map_or_else(
                || {
                    let listed = (0..probe_count(wram))
                        .filter(|&row| byte(wram, at(d::ITEM_LIST) + 2 * row) == object);
                    u32::try_from(listed.count()).unwrap_or(0)
                },
                |bag| bag.units_of(object),
            )
        });
        let asking = Self::question(Kind::Shop, wram);
        let string = word(wram, d::MESSAGE_STRING);
        // The page of a question holds its answers after the words said, which end at their closing quote
        let mut said = context.text.message.clone();
        if !context.text.own
            && matches!(string, ASK_TRADE | ASK_MORE)
            && let Some(end) = said.rfind('"')
        {
            said.truncate(end + 1);
        }
        // The refusal of a sale names the object it is about: the original's line is the Dragon Radar's
        if !context.text.own
            && trade == Some(Trade::Sell)
            && string == SALE_REFUSED
            && let Some(entry) = entries.get(cursor)
        {
            said = refusal_line(&entry.name);
        }
        let answers = if string == ASK_TRADE { ["Buy", "Sell"] } else { ["Yes", "No"] };
        ShopView {
            // Empty for a shop with nobody in it.
            keeper: if pack.is_some_and(PackShop::keeperless) {
                String::new()
            } else {
                context.text.keeper.clone().unwrap_or_else(|| {
                    if pack.is_some() { "Baba" } else { shopkeeper(wram) }.to_owned()
                })
            },
            face: pack.and_then(PackShop::portrait),
            zeni: word(wram, d::ZENI),
            list: trade,
            entries,
            cursor,
            help,
            held,
            message: Message {
                text: without_leading_zeros(&said),
                more: read(wram, d::MESSAGE_STATE) == 0x83,
                question: asking.then(|| (answers, byte(wram, CHOICE).min(1))),
            },
        }
    }
}

/// What the shop says of an object it does not buy.
fn refusal_line(name: &str) -> String {
    format!("The {name} can't be sold.")
}

/// A message with its figures as the rest of the screen writes them: the game pads its numbers with zeros.
fn without_leading_zeros(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_number = false;
    while let Some(c) = chars.next() {
        let leading = !in_number && c == '0' && chars.peek().is_some_and(char::is_ascii_digit);
        if !leading {
            in_number = c.is_ascii_digit();
            out.push(c);
        }
    }
    out
}

fn probe_count(wram: &[u8]) -> usize {
    usize::from(read(wram, d::ITEM_COUNT)).min(LIST_FULL)
}

/// The wishes already made and the wishes left, from the state word of the Dragon Balls' entry.
fn made(probe: &MenuProbe<'_>, wram: &[u8]) -> ([bool; 3], u8) {
    let row = probe.page().map_or(0, usize::from) * 8 + usize::from(read(wram, d::MENU_ROW));
    let state = word(wram, d::ITEM_EXTRA + 2 * u32::try_from(row).unwrap_or(0));
    let [flags, points] = state.to_le_bytes();
    (WISH_FLAGS.map(|flag| flags & flag != 0), points / WISH_POINTS)
}

fn wish_view(probe: &MenuProbe<'_>, wram: &[u8], text: &SkinText) -> WishView {
    let (made, left) = made(probe, wram);
    let cursor = probe.cursor().unwrap_or(0);
    let state = match read(wram, d::EFFECT_STEP) {
        5 | 6 => Wishing::List { cursor: Some(cursor.min(2)), made },
        7 => Wishing::Fighter { party: probe.party(), cursor },
        _ => Wishing::Granting { made },
    };
    let waiting = read(wram, d::MESSAGE_STATE);
    let message = (waiting & 0x80 != 0 && !text.message.is_empty())
        .then(|| (text.message.clone(), waiting == 0x83));
    WishView { state, left, message }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssd_menus::view::ObjectLabel;

    fn a() -> Joypad {
        Joypad { a: true, ..Joypad::default() }
    }

    fn step(skins: &mut Skins, kind: Kind, wram: &[u8], live: Joypad) -> Joypad {
        let mut pad = live;
        skins.input(Some(kind), wram, &mut pad);
        pad
    }

    #[test]
    fn the_shop_gets_the_a_at_once() {
        let wram = vec![0; 0x2_0000];
        assert_eq!(step(&mut Skins::default(), Kind::Shop, &wram, a()), a());
    }

    /// The Sell list of a shop with no pack shop (or a pack shop that lists nothing of the bag), the cursor on `row`, the
    /// original saying its refusal: the objects of the list, each as `(object, attribute byte)`.
    fn refusal_view(stock: &[(u8, u8)], row: u8) -> ShopView {
        let mut wram = vec![0; 0x2_0000];
        wram[at(d::GAME_MODE)] = TOWN_MODE;
        wram[at(d::SHOP_MODE)] = 0x81;
        wram[at(d::SHOP_STEP)] = 4;
        wram[at(d::SHOP_STOCK_COUNT)] = stock.len() as u8;
        wram[at(d::MENU_ROW)] = row;
        wram[at(d::MESSAGE_STRING)..at(d::MESSAGE_STRING) + 2]
            .copy_from_slice(&SALE_REFUSED.to_le_bytes());
        for (k, &(object, attribute)) in stock.iter().enumerate() {
            wram[at(d::SHOP_STOCK) + 2 * k] = object;
            wram[at(d::SHOP_STOCK) + 2 * k + 1] = attribute;
        }
        let mut labels = Labels { objects: vec![ObjectLabel::default(); 24], ..Labels::default() };
        for (object, name, price) in
            [(2, "Medkit", Some(6)), (3, "Capsule", Some(0)), (23, "D.Radar", None)]
        {
            labels.objects[object] =
                ObjectLabel { name: name.into(), price, ..ObjectLabel::default() };
        }
        let keeper = Keeper::new(ssd_menus::bag::Rules { slots: 60, stack: 99 });
        let text = SkinText {
            message: "Impossible! You'll need this to find the Dragonballs!".into(),
            keeper: None,
            own: false,
        };
        let vram = [];
        let context = Context {
            labels: &labels,
            keeper: &keeper,
            pack_shops: &[],
            text: &text,
            slots: std::array::from_fn(|_| SlotState::Empty),
            marks: [false; SLOTS],
            narrow: false,
            vram: &vram,
        };
        Skins::shop_view(&wram, &context)
    }

    #[test]
    fn a_shop_on_namek_is_kept_by_a_namekian() {
        let mut wram = vec![0; 0x2_0000];
        for (place, name) in
            [(0x07, "Baba"), (0x10, "Baba"), (0x12, "Baba"), (0x17, "Namekian"), (0x83, "Namekian")]
        {
            wram[at(d::LANDING_SPOT)] = place;
            assert_eq!(shopkeeper(&wram), name, "place {place:02X}");
        }
    }

    #[test]
    fn the_training_room_is_not_drawn_as_a_shop() {
        let mut wram = vec![0; 0x2_0000];
        wram[at(d::GAME_MODE)] = TOWN_MODE;
        wram[at(d::FIELD_STATE)] = 1;
        // Machine 1 is the shop, 0 the training room, 2 the drop of an object with a full bag
        for (mode, kind) in [(0x81, Some(Kind::Shop)), (0x80, None), (0x82, None)] {
            wram[at(d::SHOP_MODE)] = mode;
            let labels = Labels::default();
            let probe = MenuProbe::new(&wram, &labels);
            assert_eq!(Skins::default().kind(&probe, &wram, false), kind, "mode {mode:02X}");
        }
    }

    #[test]
    fn the_hd_shop_with_nobody_in_it_has_no_name_and_no_face() {
        let own = ssd_mod::shop::Own { keeperless: true, lines: Vec::new() };
        let sells = vec![ssd_mod::shop::Entry { object: 2, price: 6 }];
        let shop = ssd_mod::shop::Shop {
            map: 66,
            object: 0,
            portrait: None,
            name: None,
            sells,
            buys: Vec::new(),
            own,
        };
        let lines =
            ssd_mod::shop_lines::Built { map: 66, object: 0, keeperless: true, lines: Vec::new() };
        let item = ssd_mod::shop::encode(&[shop]).unwrap();
        let shops = crate::mods::with_shop_lines(
            crate::mods::pack_shops(&item),
            &ssd_mod::shop_lines::encode(&[lines]),
        );
        assert!(shops[0].keeperless());
        let mut wram = vec![0; 0x2_0000];
        let block = (crate::mods::SHOP_BLOCK - 0x7E_0000) as usize;
        wram[block..block + 5].copy_from_slice(b"SSDs");
        wram[at(d::MAP_ID)] = 66;
        let keeper = Keeper::new(ssd_menus::bag::Rules { slots: 60, stack: 99 });
        let (labels, text, vram) = (Labels::default(), SkinText::default(), []);
        let context = Context {
            labels: &labels,
            keeper: &keeper,
            pack_shops: &shops,
            text: &text,
            slots: std::array::from_fn(|_| SlotState::Empty),
            marks: [false; SLOTS],
            narrow: false,
            vram: &vram,
        };
        let view = Skins::shop_view(&wram, &context);
        assert_eq!((view.keeper.as_str(), view.face), ("", None));
    }

    #[test]
    fn a_refused_sale_names_the_object_of_its_row() {
        // The story's key item (bit 2 of its attribute byte) is the one refused, whichever row it is on
        for row in [0, 2] {
            let mut stock = [(2, 0), (3, 0), (2, 0)];
            stock[usize::from(row)] = (23, NOT_SOLD);
            let view = refusal_view(&stock, row);
            assert_eq!(view.message.text, "The D.Radar can't be sold.");
            assert_eq!(view.entries[usize::from(row)].price, None);
        }
        // A row that sells is priced, one with no price is refused like the Radar
        let view = refusal_view(&[(2, 0), (3, 0)], 1);
        assert_eq!(view.entries[0].price, Some(6));
        assert_eq!(view.entries[1].price, None);
        assert_eq!(view.message.text, "The Capsule can't be sold.");
    }

    #[test]
    fn the_figures_of_a_message_lose_their_leading_zeros() {
        for (padded, plain) in [("be 006 Zeni.", "be 6 Zeni."), ("000, 100, 040", "0, 100, 40")] {
            assert_eq!(without_leading_zeros(padded), plain);
        }
    }

    #[test]
    fn a_is_start_on_the_title_and_stays_back_after_it() {
        let wram = vec![0; 0x2_0000];
        let mut skins = Skins::default();
        let start = Joypad { start: true, ..Joypad::default() };
        assert_eq!(step(&mut skins, Kind::Title, &wram, a()), start);
        assert_eq!(step(&mut skins, Kind::Title, &wram, a()), start);
        assert_eq!(step(&mut skins, Kind::Continue, &wram, a()), Joypad::default());
        step(&mut skins, Kind::Continue, &wram, Joypad::default());
        assert_eq!(step(&mut skins, Kind::Continue, &wram, a()), a());
    }

    #[test]
    fn a_slot_looked_at_again_keeps_hd_screens_up() {
        let labels = Labels::default();
        let mut wram = vec![0; 0x2_0000];
        let mut skins = Skins::default();
        let mut seen = |mode: u8, field: u8, step: u8| {
            wram[at(d::GAME_MODE)] = mode;
            wram[at(d::FIELD_STATE)] = field;
            wram[at(d::MENU_STEP)] = step;
            let kind = skins.kind(&MenuProbe::new(&wram, &labels), &wram, false);
            skins.input(kind, &wram, &mut Joypad::default());
            kind
        };
        assert_eq!(seen(CONTINUE_MODE, LOAD_DRAWS, 2), Some(Kind::Continue));
        // The party of the slot is drawn, then asked about, at a step that is not the first one
        assert_eq!(seen(LOAD_MODE, LOAD_DRAWS, 4), Some(Kind::Continue));
        assert_eq!(seen(LOAD_MODE, LOAD_FIELD_STATE, 4), Some(Kind::Load));
        // Yes: the question stays while the original fades its windows, then the map loads with nothing over it
        assert_eq!(seen(MAP_MODE, LOAD_DRAWS, 0), Some(Kind::Load));
        assert_eq!(seen(MAP_MODE | 0x80, LOAD_DRAWS, 0), None);
        assert_eq!(seen(MAP_MODE, LOAD_DRAWS, 0), None);
    }

    #[test]
    fn left_and_right_choose_the_answer_before_a_load() {
        let wram = vec![0; 0x2_0000];
        let right = Joypad { right: true, ..Joypad::default() };
        let down = Joypad { down: true, ..Joypad::default() };
        assert_eq!(step(&mut Skins::default(), Kind::Load, &wram, right), down);
        assert_eq!(step(&mut Skins::default(), Kind::Continue, &wram, right), right);
    }
}
