//! HD screens drawn over screens the original keeps in charge of: the shop, the training room, the gravity machine, the
//! questions and messages of Talk and Look, the Dragon Radar, Porunga's wishes, the title's menu, the Continue list and its
//! question. The moments between the HD menu and the original's own picture are here too (a message about to be written, a
//! take-off, a landing): the original's command window and faces are still up then, and the field covers them. Each is recognised in work RAM, drawn from it, and gets no input of
//! its own: the presses go to the game as they are, except that
//!
//! - Left and Right also choose between two answers, which the original sets one under the other;
//! - on the title's menu, which the original confirms with Start, A is Start.
//!
//! A replay records what the game saw, so none of this reaches it.

use super::battle::Windows;
use super::{MenuProbe, keeper::Keeper};
use crate::data as d;
use crate::mods::{PackShop, open_shop, selected_gravity};
use ssd_menus::bag::LIST_FULL;
use ssd_menus::options::video::Aspect;
use ssd_menus::screens::battle::battle_screen;
use ssd_menus::screens::shop::{Count, Entry, Message, ShopView, Trade, shop_screen};
use ssd_menus::screens::title::{LoadView, load_screen, title_menu};
use ssd_menus::screens::training::{
    self, Behind, Fighter, Fighters, TrainingView, empty_screen, field_screen, flight_screen,
    gravity_screen, message_screen, training_screen,
};
use ssd_menus::screens::wishes::{WishView, Wishing, wish_screen};
use ssd_menus::screens::{
    ContinueView, SAVE_SLOTS as SLOTS, SlotState, continue_screen, loading_screen,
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
/// The load question and the field after closing Status share this mode.
const LOAD_MODE: u8 = 0x03;
/// The field after leaving a building.
const AFTER_BUILDING: u8 = 0x05;
/// `game_mode` of the map, without the init flag it takes once the screen before it has gone.
const MAP_MODE: u8 = 0x00;
const TOWN_MODE: u8 = 0x01;
/// `game_mode` of a chapter's map reached by the story (a new game, the next chapter), until it is left or loaded again.
const FIELD_MODE: u8 = 0x06;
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

/// The training rooms: the machine of `shop_mode` with its steps, whose cursors are [`CHOICE`] and the byte after it.
const TRAINING_MACHINE: u8 = 0;
const TRAIN_WHAT: u8 = 1;
const TRAIN_WHO: [u8; 3] = [2, 3, 4];
const TRAIN_WHO_TAKES: u8 = 4;
const TRAIN_FIGHT: u8 = 6;
/// The place of the leader on the map and of the camera, two words each: x, y.
const LEADER: usize = 0x01A2;
const CAMERA: usize = 0x0033;
/// The trainings the room still gives, and the price of the fight it offers (`03:A587`).
const TRAININGS_LEFT: usize = 0x01E4;
const FIGHT_COST: usize = 0x10C6;
/// The first character no trainer takes: the guests of Namek (`03:A48F`).
const FIRST_GUEST: u8 = 8;
/// The maps a data pack adds: who trains there is not known.
const FIRST_PACK_MAP: u8 = 64;
/// The narration's string table, with the strings of the training room and of the questions.
const NARRATION: u8 = 3;
const BEGIN_TRAINING: [u16; 3] = [0x23, 0x24, 0x25];
const TRAIN_FIGHT_OR_KI: u16 = 0x27;
const WHICH_WARRIOR: u16 = 0x28;
const READY: u16 = 0x9D;
const LOOK_INSIDE: u16 = 0x09;
const REGENERATE: u16 = 0x47;
const WHAT_DO_YOU_WANT: [u16; 2] = [0x93, 0x94];
const GRAVITY: u16 = 0x46;
/// The narration a scene shows before the gravity machine's number (the warning, the days left), and the question of the
/// healing pod, whose scene starts when the party steps on it: a scene has them, not Talk or Look.
const OF_A_SCENE: [u16; 3] = [0x45, 0x91, REGENERATE];
/// The message of the healing pod, and the game's own message lists (a pack's message has lists of its own).
const POD_MESSAGE: u16 = 0xD4;
const GAME_LISTS: [u8; 3] = [0x00, 0x80, 0x07];
/// The frames a scene's window stays in the original's picture after its message has closed.
const LINGERS: u8 = 4;
/// The states of a message: a page that waits for A, and a question that waits for its answer.
const WAITS: u8 = 0x83;
const ASKS: [u8; 2] = [0x90, 0x91];
/// The screens of the take-off and of the landing.
const FLIGHT_SCREENS: [u8; 2] = [1, 5];
/// The command windows, where Talk and Look start their message, and the field's state while the menu holds it and
/// while a scene takes over from it.
const COMMAND_SCREENS: [u8; 2] = [0, 13];
const MENU_HOLDS: u8 = 1;
const SCENE_STARTS: u8 = 5;
/// The longest the field covers the original's command window before a message, in frames: past it the original is
/// showing something of its own.
const LONGEST_HOLD: u8 = 60;

/// A screen the original is on that the HD draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Shop,
    /// The training room, from "Begin the training?" to its last word.
    Training,
    Gravity,
    /// A message or a question with nobody speaking, after Talk or Look.
    Message,
    /// A message of Talk or Look before its first letter: the original's command window is still up.
    Held,
    /// The end of a message of Talk or Look, until the field is free.
    Closed,
    /// A scene's message before its first letter or just closed: the original's window is up, empty or with its last text.
    Blank,
    /// The take-off and the landing, from the command window to the free field.
    Flight,
    Radar,
    Wishes,
    /// The use of the radar or of the Dragon Balls before its effect: the original's item windows are covered.
    Using(u8),
    Title,
    Continue,
    Load,
    /// The battle's menu windows (see `battle`).
    Battle,
    /// The way to the save of a slot under way (see `super::load`).
    Loading(u8),
}

/// The skins' own state: whether the shop is up, and the A kept from the game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Skins {
    /// The shop was recognised and the field is still held: its windows stay up between its messages.
    shop: bool,
    /// The training room was up and the field is still held.
    training: bool,
    /// A message of Talk or Look was up and the field is still held.
    message: bool,
    /// The frames left of the window of a scene's message.
    lingers: u8,
    /// The frames the message about to begin has been waited for (0 for none).
    held: u8,
    /// The party was taking off or landing.
    flight: bool,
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

/// The cursor of a question, or of the Continue list.
pub(super) fn choice(wram: &[u8]) -> u8 {
    byte(wram, CHOICE)
}

/// The cursor of the title's menu: 0 the new game, else Continue.
pub(super) fn title_cursor(wram: &[u8]) -> u8 {
    byte(wram, TITLE_CURSOR)
}

/// The title is on, from its first picture to the choice of its menu.
pub(super) fn title_runs(wram: &[u8]) -> bool {
    read(wram, d::GAME_MODE) == TITLE_MODE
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
            // The picture of the first free frame still has the original's windows
            if !lifted {
                return None;
            }
            let ended = (self.message || self.training).then_some(Kind::Closed);
            return if self.flight { Some(Kind::Flight) } else { ended };
        }
        // A message that starts can still have the string of the shop's last one: a training room entered after a shop
        // would come up as the shop, and stay so while the field is held
        let says = shop_message(wram) && message_written(wram);
        if matches!(mode, MAP_MODE | TOWN_MODE) && (self.shop || shop_runs(wram) || says) {
            return Some(Kind::Shop);
        }
        if let Some(kind) = self.field_kind(probe, wram, lifted) {
            return Some(kind);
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

    /// The screens of the map with its field held: the training room, the gravity machine, the messages of Talk and Look and
    /// the flight. After a training the room's `game_mode` is the map's instead of the town's, so both are taken.
    fn field_kind(self, probe: &MenuProbe<'_>, wram: &[u8], lifted: bool) -> Option<Kind> {
        let mode = read(wram, d::GAME_MODE);
        let holds = read(wram, d::FIELD_STATE) == MENU_HOLDS;
        // The field keeps the mode of Status or a building exit. Recognise these only
        // while the original is carrying out a command from the field menu.
        let field = match mode {
            MAP_MODE | TOWN_MODE | FIELD_MODE => true,
            LOAD_MODE | AFTER_BUILDING => lifted && holds,
            _ => false,
        };
        if probe.in_battle() || !field {
            return None;
        }
        let closes = read(wram, d::FIELD_STATE) == SCENE_STARTS;
        if training_runs(wram) || (self.training && (holds || closes)) {
            return Some(Kind::Training);
        }
        let state = read(wram, d::MESSAGE_STATE);
        let up = state & 0x80 != 0;
        let command =
            holds && lifted && probe.screen().is_some_and(|s| COMMAND_SCREENS.contains(&s));
        let written = message_written(wram);
        if command
            && self.held < LONGEST_HOLD
            && ((self.held > 0 && !written) || (up && word(wram, d::MESSAGE_WORD) == 0))
        {
            return Some(Kind::Held);
        }
        if let Some(string) = narration(wram) {
            if BEGIN_TRAINING.contains(&string) {
                return Some(Kind::Training);
            }
            if string == GRAVITY {
                return Some(Kind::Gravity);
            }
            if (command && read(wram, d::SHOP_MODE) & SHOP_RUNS == 0)
                || OF_A_SCENE.contains(&string)
            {
                return Some(Kind::Message);
            }
        }
        let pod = up
            && word(wram, d::MESSAGE_WORD) == 0
            && word(wram, d::MESSAGE_NUMBER) == POD_MESSAGE
            && GAME_LISTS == [0, 1, 2].map(|byte| read(wram, d::MESSAGE_LISTS + byte));
        if closes && !lifted && (pod || (self.lingers > 0 && !up)) {
            return Some(Kind::Blank);
        }
        // The original's empty window and faces are up for some frames more
        if self.message && holds {
            return Some(Kind::Closed);
        }
        // A new game at Kame House also has FIELD_MODE. Only leave the original windows
        // alone on a story pack's opening map, where the patches can miss them.
        let pack_opening = mode == FIELD_MODE && read(wram, d::MAP_ID) >= FIRST_PACK_MAP;
        let flies =
            !pack_opening && probe.screen().is_some_and(|screen| FLIGHT_SCREENS.contains(&screen));
        ((holds && lifted && flies) || (self.flight && lifted && !up)).then_some(Kind::Flight)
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
            Kind::Training | Kind::Message => field_answers(wram).is_some(),
            // Not two answers, but a number Up and Down change
            Kind::Gravity => ASKS.contains(&read(wram, d::MESSAGE_STATE)),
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
        self.training = kind == Some(Kind::Training);
        self.message = matches!(kind, Some(Kind::Message | Kind::Gravity | Kind::Closed));
        self.lingers = match kind {
            Some(Kind::Message | Kind::Gravity) => LINGERS,
            Some(Kind::Blank) => self.lingers.saturating_sub(1),
            _ => 0,
        };
        self.held = if kind == Some(Kind::Held) { self.held.saturating_add(1) } else { 0 };
        self.flight = kind == Some(Kind::Flight);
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
    /// How many units the shop's trade is for, while the player chooses.
    pub count: Option<Count>,
    pub text: &'a SkinText,
    /// The slots of the cartridge, and the ones saved with a cheat on.
    pub slots: [SlotState; SLOTS],
    pub marks: [bool; SLOTS],
    /// The picture the windows must line up with.
    pub aspect: Aspect,
    pub vram: &'a [u16],
    /// The curtain is lifted: the picture kept for the menu is the field as it is behind the original's windows.
    pub lifted: bool,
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
        let choice = choice(wram);
        match kind {
            Kind::Battle => battle_screen(&probe.battle_view(
                Windows::of(wram).and(self.picture).and(Windows::shown(wram, context.vram)),
                &context.text.message,
                context.aspect,
            )),
            Kind::Shop => shop_screen(&Self::shop_view(wram, &context)),
            Kind::Loading(slot) => loading_screen(slot),
            Kind::Training => training_screen(&training_view(probe, wram, context.text)),
            Kind::Gravity => {
                let gravity = selected_gravity(wram).unwrap_or(10 * (u16::from(choice.min(9)) + 1));
                gravity_screen(gravity, behind(context.lifted, context.aspect))
            }
            Kind::Message => message_screen(
                &field_message(wram, context.text),
                behind(context.lifted, context.aspect),
            ),
            Kind::Held | Kind::Closed => field_screen(),
            Kind::Blank => empty_screen(context.aspect),
            Kind::Flight => flight_screen(on_screen(wram)),
            Kind::Radar => radar_screen(context.aspect),
            Kind::Using(RADAR) => radar_cover(),
            Kind::Using(_) => wish_screen(&WishView {
                state: Wishing::List { cursor: None, made: made(probe, wram).0 },
                left: made(probe, wram).1,
                message: None,
            }),
            Kind::Wishes => wish_screen(&wish_view(probe, wram, context.text)),
            Kind::Title => title_menu(u8::from(title_cursor(wram) != 0), context.aspect),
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
        let (trade, entries) =
            shop_entries(wram, context.labels, context.keeper, context.pack_shops);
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
                |bag| bag.units_of(object).saturating_sub(context.keeper.selling().into()),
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
            count: context.count,
            message: Message {
                text: without_leading_zeros(&said),
                more: read(wram, d::MESSAGE_STATE) == 0x83,
                question: asking.then(|| (answers, byte(wram, CHOICE).min(1))),
            },
        }
    }
}

/// The list the shop shows and its entries, priced as the original trades them.
pub(super) fn shop_entries(
    wram: &[u8],
    labels: &Labels,
    keeper: &Keeper,
    pack_shops: &[PackShop],
) -> (Option<Trade>, Vec<Entry>) {
    let pack = open_shop(wram, pack_shops);
    let trade = Skins::list(wram);
    let count = usize::from(read(wram, d::SHOP_STOCK_COUNT)).min(LIST_FULL);
    let entries = (0..if trade.is_some() { count } else { 0 })
        .map(|row| {
            let object = byte(wram, at(d::SHOP_STOCK) + 2 * row);
            let attribute = byte(wram, at(d::SHOP_STOCK) + 2 * row + 1);
            let label = labels.objects.get(usize::from(object));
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
                units: selling.then(|| keeper.stock_at(wram, row).unwrap_or(1)),
            }
        })
        .collect();
    (trade, entries)
}

fn behind(lifted: bool, aspect: Aspect) -> Behind {
    if lifted { Behind::Field } else { Behind::Game(aspect) }
}

/// The training room's machine runs.
fn training_runs(wram: &[u8]) -> bool {
    let mode = read(wram, d::SHOP_MODE);
    mode & SHOP_RUNS != 0 && mode & MACHINE_BITS == TRAINING_MACHINE
}

/// Where the party stands on the original's screen.
fn on_screen(wram: &[u8]) -> [f32; 2] {
    let at = |place: usize| i16::from_le_bytes([wram[place], wram[place + 1]]);
    [0, 2].map(|axis| f32::from(at(LEADER + axis).wrapping_sub(at(CAMERA + axis))))
}

/// Whether the message in sight has begun: before its first letter its string is still the one of the message before.
fn message_written(wram: &[u8]) -> bool {
    let state = read(wram, d::MESSAGE_STATE);
    let begun = state & 0x80 != 0 && state & 0x0F != 0 && read(wram, d::MESSAGE_HANDLER) == 0;
    begun || ASKS.contains(&state)
}

/// The string of the narration the message in sight is on.
fn narration(wram: &[u8]) -> Option<u16> {
    let up = read(wram, d::MESSAGE_STATE) & 0x80 != 0;
    (up && read(wram, d::MESSAGE_TABLE) == NARRATION).then(|| word(wram, d::MESSAGE_STRING))
}

/// The two answers the original waits on in a training room or after Talk and Look.
fn field_answers(wram: &[u8]) -> Option<[&'static str; 2]> {
    let state = read(wram, d::MESSAGE_STATE);
    let string = word(wram, d::MESSAGE_STRING);
    if training_runs(wram) {
        // The room takes the answer with its message already down
        return match (read(wram, d::SHOP_STEP), string) {
            _ if state != 0 && !ASKS.contains(&state) => None,
            (TRAIN_WHAT, TRAIN_FIGHT_OR_KI) => Some(["Fight", "Raise KI"]),
            (TRAIN_FIGHT, READY) => Some(["Yes", "No"]),
            _ => None,
        };
    }
    if !ASKS.contains(&state) || read(wram, d::MESSAGE_TABLE) != NARRATION {
        return None;
    }
    match string {
        LOOK_INSIDE | REGENERATE => Some(["Yes", "No"]),
        _ if BEGIN_TRAINING.contains(&string) => Some(["Yes", "No"]),
        _ if WHAT_DO_YOU_WANT.contains(&string) => Some(["Eat", "Nothing"]),
        _ => None,
    }
}

/// The original's message with its question: the page of a question holds its answers after the words asked.
fn field_message(wram: &[u8], text: &SkinText) -> Message {
    let string = word(wram, d::MESSAGE_STRING);
    let asks = [LOOK_INSIDE, REGENERATE, READY, TRAIN_FIGHT_OR_KI].contains(&string)
        || BEGIN_TRAINING.contains(&string)
        || WHAT_DO_YOU_WANT.contains(&string);
    let said = if asks { asked(&text.message) } else { text.message.trim() };
    Message {
        text: without_leading_zeros(said),
        more: read(wram, d::MESSAGE_STATE) == WAITS,
        question: field_answers(wram).map(|answers| (answers, byte(wram, CHOICE).min(1))),
    }
}

/// The words of a question up to its mark (and the quote that closes it); the whole text when it has none.
fn asked(text: &str) -> &str {
    let Some((at, mark)) = text.char_indices().rfind(|(_, c)| matches!(c, '?' | '\u{ff1f}')) else {
        return text.trim();
    };
    let end = at + mark.len_utf8();
    let quote = text[end..].chars().next().filter(|c| matches!(c, '"' | '\u{201d}' | '\u{300d}'));
    text[..end + quote.map_or(0, char::len_utf8)].trim()
}

/// Who trains the party in the room it is in, as [`shopkeeper`] tells the shops: Yamcha on Earth.
fn trainer(wram: &[u8]) -> &'static str {
    if read(wram, d::MAP_ID) >= FIRST_PACK_MAP {
        ""
    } else if read(wram, d::LANDING_SPOT) < FIRST_NAMEK_SHOP {
        "Yamcha"
    } else {
        "Namekian"
    }
}

fn training_view(probe: &MenuProbe<'_>, wram: &[u8], text: &SkinText) -> TrainingView {
    let runs = training_runs(wram);
    let step = if runs { read(wram, d::SHOP_STEP) } else { 0 };
    let string = word(wram, d::MESSAGE_STRING);
    let up = read(wram, d::MESSAGE_STATE) & 0x80 != 0;
    let mut message = field_message(wram, text);
    let choosing = runs && TRAIN_WHO.contains(&step);
    // Between two messages the string is still the one before, until the next one's first letter
    let stale = (choosing && string != WHICH_WARRIOR) || (!runs && !message_written(wram));
    if stale {
        message.text.clear();
    }
    let fighters = choosing.then(|| {
        let cells = probe.training_rows().into_iter().map(|cell| {
            cell.map(|(character, member)| Fighter { member, trains: character < FIRST_GUEST })
        });
        let takes = step == TRAIN_WHO_TAKES && !up;
        let (column, row) = (byte(wram, CHOICE), byte(wram, CHOICE + 1));
        Fighters {
            cells: cells.collect(),
            cursor: takes.then(|| row.min(2) * training::COLUMNS as u8 + column.min(2)),
        }
    });
    let help = match message.question {
        Some((["Fight", _], 0)) => "Fight the monsters here and earn Zeni.",
        Some((["Fight", _], _)) => "One warrior trains to raise the KI.",
        _ => "",
    };
    TrainingView {
        trainer: trainer(wram).to_owned(),
        left: byte(wram, TRAININGS_LEFT),
        zeni: word(wram, d::ZENI),
        cost: (step == TRAIN_FIGHT && string == READY).then(|| byte(wram, FIGHT_COST)),
        fighters,
        help,
        message: (runs || up).then_some(message),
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
            count: None,
            text: &text,
            slots: std::array::from_fn(|_| SlotState::Empty),
            marks: [false; SLOTS],
            aspect: Aspect::Wide,
            vram: &vram,
            lifted: true,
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
        let kinds = [(0x81, Some(Kind::Shop)), (0x80, Some(Kind::Training)), (0x82, None)];
        for (mode, kind) in kinds {
            wram[at(d::SHOP_MODE)] = mode;
            let labels = Labels::default();
            let probe = MenuProbe::new(&wram, &labels);
            assert_eq!(Skins::default().kind(&probe, &wram, false), kind, "mode {mode:02X}");
        }
    }

    /// Work RAM with the field held in `mode` on the screen `screen`, and the message `(table, string)` in `state`.
    fn held_field(mode: u8, screen: u8, state: u8, string: (u8, u16)) -> Vec<u8> {
        let mut wram = vec![0; 0x2_0000];
        wram[at(d::GAME_MODE)] = mode;
        wram[at(d::FIELD_STATE)] = MENU_HOLDS;
        wram[at(d::MENU_SCREEN)] = screen;
        wram[at(d::MESSAGE_STATE)] = state;
        wram[at(d::MESSAGE_WORD)] = 2;
        wram[at(d::MESSAGE_TABLE)] = string.0;
        wram[at(d::MESSAGE_STRING)..at(d::MESSAGE_STRING) + 2]
            .copy_from_slice(&string.1.to_le_bytes());
        wram
    }

    fn kind_of(skins: Skins, wram: &[u8], lifted: bool) -> Option<Kind> {
        let labels = Labels::default();
        skins.kind(&MenuProbe::new(wram, &labels), wram, lifted)
    }

    #[test]
    fn the_training_room_keeps_its_screen_after_a_training() {
        // The room is the town's mode when the party walks in, and the map's once a training has ended
        for mode in [TOWN_MODE, MAP_MODE] {
            let asks = held_field(mode, 13, 0x91, (NARRATION, BEGIN_TRAINING[2]));
            assert_eq!(kind_of(Skins::default(), &asks, true), Some(Kind::Training));
            let mut picks = held_field(mode, 13, 0, (NARRATION, WHICH_WARRIOR));
            picks[at(d::SHOP_MODE)] = SHOP_RUNS;
            assert_eq!(kind_of(Skins::default(), &picks, true), Some(Kind::Training));
            // Its machine has ended: the screen stays while the field is held, and goes with the first free frame
            let up = Skins { training: true, ..Skins::default() };
            let mut ended = held_field(mode, 13, 0, (NARRATION, WHICH_WARRIOR));
            assert_eq!(kind_of(up, &ended, true), Some(Kind::Training));
            ended[at(d::FIELD_STATE)] = 0;
            assert_eq!(kind_of(up, &ended, true), Some(Kind::Closed));
            assert_eq!(kind_of(up, &ended, false), None);
        }
    }

    #[test]
    fn a_room_entered_after_a_shop_does_not_come_up_as_the_shop() {
        // The first message of a room starts with the string of the last one, here the shop's "Anything else?"
        let mut starts = held_field(TOWN_MODE, 13, 0x80, (SHOP_TABLE, ASK_MORE));
        starts[at(d::MESSAGE_WORD)] = 0;
        let mut skins = Skins::default();
        let kind = kind_of(skins, &starts, true);
        assert_ne!(kind, Some(Kind::Shop));
        step(&mut skins, kind.unwrap_or(Kind::Held), &starts, Joypad::default());
        let mut picks = held_field(TOWN_MODE, 13, 0, (NARRATION, WHICH_WARRIOR));
        picks[at(d::SHOP_MODE)] = SHOP_RUNS;
        picks[at(d::SHOP_STEP)] = TRAIN_WHO_TAKES;
        assert_eq!(kind_of(skins, &picks, true), Some(Kind::Training));
        // A shop's own message is the shop's from its first letter
        let says = held_field(TOWN_MODE, 13, 0x81, (SHOP_TABLE, ASK_TRADE));
        assert_eq!(kind_of(Skins::default(), &says, true), Some(Kind::Shop));
    }

    fn training(step: u8, string: u16, cursor: [u8; 2], message: &str) -> TrainingView {
        let mut wram = held_field(TOWN_MODE, 13, 0, (NARRATION, string));
        wram[at(d::SHOP_MODE)] = SHOP_RUNS;
        wram[at(d::SHOP_STEP)] = step;
        wram[CHOICE..CHOICE + 2].copy_from_slice(&cursor);
        wram[TRAININGS_LEFT] = 9;
        wram[FIGHT_COST] = 20;
        // Two fighters of the party, a guest, and one who has left
        for (row, (flags, character)) in
            [(0xC0, 1), (0xC0, 7), (0xC0, FIRST_GUEST), (0x80, 3)].into_iter().enumerate()
        {
            let record = at(d::PARTY_RECORDS) + 32 * row;
            wram[record] = flags;
            wram[record + 0x1C] = character;
        }
        let labels = Labels::default();
        let text = SkinText { message: message.into(), ..SkinText::default() };
        training_view(&MenuProbe::new(&wram, &labels), &wram, &text)
    }

    #[test]
    fn what_the_trainer_says_once_the_machine_has_ended_is_shown_from_its_first_letter() {
        let labels = Labels::default();
        let said = |state: u8, handler: u8| {
            // "Nothing yet.": the refusal of a fight the party cannot pay for
            let mut wram = held_field(TOWN_MODE, 13, state, (NARRATION, 0x9C));
            wram[at(d::MESSAGE_HANDLER)] = handler;
            let text = SkinText { message: "\"Nothing yet.\"".into(), ..SkinText::default() };
            let view = training_view(&MenuProbe::new(&wram, &labels), &wram, &text);
            view.message.expect("a message is up").text
        };
        assert_eq!(said(WAITS, 0), "\"Nothing yet.\"");
        assert_eq!(said(ASKS[0], 0), "\"Nothing yet.\"");
        assert_eq!(said(0x80, 0), "", "the string is still the one of the message before");
        assert_eq!(said(0x81, 1), "");
    }

    #[test]
    fn the_training_rooms_steps_are_read_from_its_machine() {
        let view = training(TRAIN_WHAT, TRAIN_FIGHT_OR_KI, [1, 0], "Which? Fight Raise KI");
        let message = view.message.expect("a question");
        assert_eq!(
            (message.text.as_str(), message.question),
            ("Which?", Some((["Fight", "Raise KI"], 1)))
        );
        assert_eq!((view.left, view.cost, view.trainer.as_str()), (9, None, "Yamcha"));

        let view = training(TRAIN_WHO_TAKES, WHICH_WARRIOR, [2, 1], "Which warrior?");
        let fighters = view.fighters.expect("the grid");
        assert_eq!(fighters.cursor, Some(5));
        let trains: Vec<_> =
            fighters.cells.iter().map(|cell| cell.as_ref().map(|cell| cell.trains)).collect();
        assert_eq!(trains[..4], [Some(true), Some(true), Some(false), None]);
        assert_eq!(trains.len(), training::CELLS);

        let view = training(TRAIN_FIGHT, READY, [0, 0], "\"Are you ready?\" Yes No");
        assert_eq!(view.cost, Some(20));
        assert_eq!(view.message.expect("a question").text, "\"Are you ready?\"");
    }

    #[test]
    fn the_words_of_a_question_end_at_its_mark() {
        for (page, words) in [
            ("Begin the training? YES NO", "Begin the training?"),
            ("\"What do you want?\" Eat Nothing", "\"What do you want?\""),
            ("\u{8981}\u{958b}\u{59cb}\u{ff1f}\u{662f}", "\u{8981}\u{958b}\u{59cb}\u{ff1f}"),
            ("No mark here ", "No mark here"),
        ] {
            assert_eq!(asked(page), words);
        }
    }

    #[test]
    fn left_and_right_choose_in_the_training_room_and_change_the_gravity() {
        let right = Joypad { right: true, ..Joypad::default() };
        let down = Joypad { down: true, ..Joypad::default() };
        let asks = held_field(TOWN_MODE, 13, 0x91, (NARRATION, BEGIN_TRAINING[2]));
        assert_eq!(step(&mut Skins::default(), Kind::Training, &asks, right), down);
        let gravity = held_field(TOWN_MODE, 0, 0x91, (NARRATION, GRAVITY));
        assert_eq!(step(&mut Skins::default(), Kind::Gravity, &gravity, right), down);
        // The fighter choice is a grid: its keys are the original's
        let mut grid = held_field(TOWN_MODE, 13, 0, (NARRATION, WHICH_WARRIOR));
        grid[at(d::SHOP_MODE)] = SHOP_RUNS;
        grid[at(d::SHOP_STEP)] = TRAIN_WHO_TAKES;
        assert_eq!(step(&mut Skins::default(), Kind::Training, &grid, right), right);
    }

    #[test]
    fn the_gravity_machine_and_the_healing_pod_are_drawn_in_their_scenes() {
        let scene = |state, string| {
            let mut wram = held_field(TOWN_MODE, 0, state, (NARRATION, string));
            wram[at(d::FIELD_STATE)] = SCENE_STARTS;
            wram
        };
        assert_eq!(kind_of(Skins::default(), &scene(0x91, GRAVITY), false), Some(Kind::Gravity));
        assert_eq!(kind_of(Skins::default(), &scene(0x91, REGENERATE), false), Some(Kind::Message));
        // Another narration of a scene stays the original's
        assert_eq!(kind_of(Skins::default(), &scene(0x81, 0x48), false), None);
        // The original's window goes some frames after its message
        let mut skins = Skins::default();
        step(&mut skins, Kind::Gravity, &scene(0x91, GRAVITY), Joypad::default());
        let closed = scene(0, GRAVITY);
        for _ in 0..LINGERS {
            assert_eq!(kind_of(skins, &closed, false), Some(Kind::Blank));
            step(&mut skins, Kind::Blank, &closed, Joypad::default());
        }
        assert_eq!(kind_of(skins, &closed, false), None);
    }

    #[test]
    fn a_map_reached_by_the_story_has_the_hd_screens_too() {
        let mut gravity = held_field(FIELD_MODE, 0, 0x91, (NARRATION, GRAVITY));
        gravity[at(d::FIELD_STATE)] = SCENE_STARTS;
        assert_eq!(kind_of(Skins::default(), &gravity, false), Some(Kind::Gravity));
        let talk = held_field(FIELD_MODE, 0, 0x81, (NARRATION, 0x9E));
        assert_eq!(kind_of(Skins::default(), &talk, true), Some(Kind::Message));
        // The take-off stays the original's on the pack's map.
        let mut flies = held_field(FIELD_MODE, FLIGHT_SCREENS[0], 0, (NARRATION, 0x9E));
        flies[at(d::MAP_ID)] = FIRST_PACK_MAP;
        assert_eq!(kind_of(Skins::default(), &flies, true), None);
    }

    #[test]
    fn the_field_after_status_or_leaving_a_building_keeps_the_hd_message() {
        for mode in [LOAD_MODE, AFTER_BUILDING] {
            let talk = held_field(mode, 0, 0x81, (NARRATION, 0x9E));
            assert_eq!(kind_of(Skins::default(), &talk, true), Some(Kind::Message));
            assert_eq!(kind_of(Skins::default(), &talk, false), None);
        }
    }

    #[test]
    fn talk_with_nobody_ahead_never_shows_the_originals_windows() {
        let nothing = (NARRATION, 0x9E);
        // The message has started, and its string is still the last one's
        let mut starts = held_field(MAP_MODE, 0, 0x80, (2, 0x48));
        starts[at(d::MESSAGE_WORD)] = 0;
        let mut skins = Skins::default();
        assert_eq!(kind_of(skins, &starts, true), Some(Kind::Held));
        step(&mut skins, Kind::Held, &starts, Joypad::default());
        let written = held_field(MAP_MODE, 0, 0x81, nothing);
        assert_eq!(kind_of(skins, &written, true), Some(Kind::Message));
        step(&mut skins, Kind::Message, &written, a());
        assert_eq!(kind_of(skins, &held_field(MAP_MODE, 0, 0, nothing), true), Some(Kind::Closed));
        // Somebody speaks: their words are the original's, with their face
        let speaks = held_field(MAP_MODE, 0, 0x81, (2, 0x10));
        assert_eq!(kind_of(Skins { held: 3, ..Skins::default() }, &speaks, true), None);
        // The shopkeeper of a data pack's map does as the one of a town
        let trades = held_field(MAP_MODE, 0, 0x81, (2, ASK_TRADE));
        assert_eq!(kind_of(Skins::default(), &trades, true), Some(Kind::Shop));
        // The original's own picture is never hidden for long
        assert_eq!(kind_of(Skins { held: LONGEST_HOLD, ..Skins::default() }, &starts, true), None);
    }

    #[test]
    fn a_take_off_and_a_landing_cover_the_originals_menu_to_the_end() {
        for mode in [MAP_MODE, FIELD_MODE, LOAD_MODE, AFTER_BUILDING] {
            for screen in FLIGHT_SCREENS {
                let moves = held_field(mode, screen, 0, (0, 0));
                assert_eq!(kind_of(Skins::default(), &moves, true), Some(Kind::Flight));
                assert_eq!(kind_of(Skins::default(), &moves, false), None);
            }
        }
        let last = held_field(MAP_MODE, 0, 0, (0, 0));
        let flight = Skins { flight: true, ..Skins::default() };
        assert_eq!(kind_of(flight, &last, true), Some(Kind::Flight));
        assert_eq!(kind_of(Skins::default(), &last, true), None);
        // The camera stops at the edge of the map and the party walks on
        let mut place = vec![0; 0x2_0000];
        place[LEADER..LEADER + 4].copy_from_slice(&[60, 0, 0xA4, 6]);
        place[CAMERA..CAMERA + 4].copy_from_slice(&[0, 0, 0x2C, 6]);
        assert_eq!(on_screen(&place), [60.0, 120.0]);
        // The picture of the first free frame still has the faces
        let mut free = last;
        free[at(d::FIELD_STATE)] = 0;
        assert_eq!(kind_of(flight, &free, true), Some(Kind::Flight));
        assert_eq!(kind_of(flight, &free, false), None);
        assert_eq!(kind_of(Skins::default(), &free, true), None);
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
            count: None,
            text: &text,
            slots: std::array::from_fn(|_| SlotState::Empty),
            marks: [false; SLOTS],
            aspect: Aspect::Wide,
            vram: &vram,
            lifted: true,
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
