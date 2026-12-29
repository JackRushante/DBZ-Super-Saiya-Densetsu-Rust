//! The battle's menus. The original runs them and takes the player's buttons; the HD draws a window of its own over each
//! of the original's ([`ssd_menus::screens::battle`]). Which windows are up is read from the tile maps of them: the one
//! the original builds in work RAM, a few frames before its screen byte says so, and the picture's own, which follows.
//! Only the Menu list is the HD's own screen, with Options and Cheats under the original's three choices
//! (`driver`).
//!
//! The window along the top is the party's panel or Pick's list of fighters: a page of three records and the chosen
//! one's figures (`01:ADED`, `01:9A53`). The original's panel lists the first three records; the HD's has them all.

use super::{MenuProbe, RECORD_CHARACTER, RECORD_FLAGS, RECORD_LENGTH, RECORDS};
use super::{SCREEN_BATTLE_COMMAND, SCREEN_BATTLE_MENU};
use crate::data as d;
use ssd_menus::Member;
use ssd_menus::options::video::Aspect;
use ssd_menus::screens::UsePhase;
use ssd_menus::screens::battle::{BattleView, Choice, Column, Panel, Top};

/// The tile map of the battle's windows: 32 words a row.
const TILE_MAP: u32 = 0x7E_3000;
/// The same map in the picture's memory, in words.
const SHOWN_MAP: usize = 0x2C00;
/// The tiles of a window's top left and top right corners.
const TOP_LEFT: u16 = 0x2832;
const TOP_RIGHT: u16 = 0x2834;
/// The tile of a window's bottom left corner, and the row where the party's panel and Pick's list have it.
const BOTTOM_LEFT: u16 = 0x283B;
const TOP_WINDOW_BOTTOM: u32 = 9;
/// The offset in `party_records` of the member Pick's list has its cursor on (`01:9ABE`).
const CHOSEN: u32 = 0x7E_0C20;
/// The records of a page of Pick's list.
const PAGE: u32 = 3;
/// The most fighters a party takes into a battle: one for each card of the hand.
const FIGHTERS: u32 = 5;
/// The record's unit, which portrays it in a battle, and its class.
const RECORD_UNIT: u32 = 0x01;
const RECORD_CLASS: u32 = 0x1B;
/// The record's byte whose top bit says the member has his card of the turn (the "E" of Pick's list).
const RECORD_CARD: u32 = 0x18;
/// The cursor each of the original's battle windows keeps (bit 7 asks for a redraw): the command window, Pick or Auto,
/// and the Menu list.
const COMMAND_CURSOR: u32 = 0x7E_1122;
const ATTACK_CURSOR: u32 = 0x7E_1123;
pub(super) const LIST_CURSOR: u32 = 0x7E_1124;
/// `game_mode` of a battle's screen (without the init flag): the second after a visit to the Menu's screens.
const BATTLE_MODES: [u8; 2] = [0x02, 0x03];

/// The windows of the original's battle menus that are up, as bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Windows(u8);

impl Windows {
    const COMMANDS: u8 = 1;
    const ATTACK: u8 = 2;
    const LIST: u8 = 4;
    const MESSAGE: u8 = 8;
    const TARGETS: u8 = 16;
    /// The picture of the object under the cursor: the Item list is being drawn.
    const ITEMS: u8 = 32;
    /// The party's panel along the top.
    const PARTY: u8 = 64;
    /// Pick's list of fighters, with the chosen one's window.
    const PICK: u8 = 128;

    /// The windows the original has made in work RAM `wram`: none outside a battle's own screen.
    pub(super) fn of(wram: &[u8]) -> Self {
        Self::read(wram, |column, row| {
            let at = (TILE_MAP - 0x7E_0000 + 2 * (32 * row + column)) as usize;
            wram.get(at..at + 2).map_or(0, |tile| u16::from_le_bytes([tile[0], tile[1]]))
        })
    }

    /// The windows in the picture's tile map in `vram`: the original copies its map there some frames after it has
    /// changed it, and a window it has cleared stays in sight until then.
    pub(super) fn shown(wram: &[u8], vram: &[u16]) -> Self {
        Self::read(wram, |column, row| {
            vram.get(SHOWN_MAP + (32 * row + column) as usize).copied().unwrap_or(0)
        })
    }

    fn read(wram: &[u8], tile: impl Fn(u32, u32) -> u16) -> Self {
        let byte = |address: u32| wram.get((address - 0x7E_0000) as usize).copied().unwrap_or(0);
        if byte(d::CONTEXT_61) == 0 || !BATTLE_MODES.contains(&(byte(d::GAME_MODE) & 0x7F)) {
            return Self::default();
        }
        let corner = |column, row| tile(column, row) == TOP_LEFT;
        let mut windows = 0;
        if corner(2, 19) {
            windows |= if corner(2, 23) { Self::ATTACK } else { Self::COMMANDS };
        }
        if corner(10, 21) {
            if tile(18, 21) == TOP_RIGHT {
                windows |= Self::LIST;
            } else if tile(29, 21) == TOP_RIGHT {
                windows |= Self::MESSAGE;
            }
        }
        if corner(2, 2) && tile(11, 2) == TOP_RIGHT {
            windows |= Self::ITEMS;
        }
        // The enemy's window (X held) starts at the same corners and reaches further down: it is the original's to
        // show, with nothing of the HD's over it
        if corner(2, 2) && tile(29, 2) == TOP_RIGHT && tile(2, TOP_WINDOW_BOTTOM) == BOTTOM_LEFT {
            windows |= if corner(10, 2) { Self::PICK } else { Self::PARTY };
        }
        // (the Item list has a window there too: an enemy list belongs to an attack)
        if corner(14, 17) && windows & Self::ATTACK != 0 {
            windows |= Self::TARGETS;
        }
        Self(windows)
    }

    /// These windows and the ones of `before`: the picture may still show those of the frame before.
    pub(super) fn and(self, before: Self) -> Self {
        Self(self.0 | before.0)
    }

    pub(super) fn any(self) -> bool {
        self.0 != 0
    }

    /// Whether the original draws its Item list over its command window: the first frames of the Item row, whose
    /// screen byte is not set yet.
    pub(super) fn item_list_opening(self) -> bool {
        self.has(Self::COMMANDS) && self.has(Self::ITEMS)
    }

    fn has(self, window: u8) -> bool {
        self.0 & window != 0
    }
}

impl MenuProbe<'_> {
    /// The row the original's battle Menu list has its cursor on.
    pub(super) fn battle_list_cursor(&self) -> u8 {
        self.byte(LIST_CURSOR).unwrap_or(0) & 0x7F
    }

    /// Whether the battle's Item list is being drawn, its screen byte still the command window's.
    pub(super) fn battle_list_opening(&self) -> bool {
        self.screen() == Some(SCREEN_BATTLE_COMMAND) && Windows::of(self.wram).item_list_opening()
    }

    /// Whether the battle's Menu (Stats, Order, Text) is the original's screen.
    #[must_use]
    pub fn battle_menu_list(&self) -> bool {
        self.in_battle() && self.screen() == Some(SCREEN_BATTLE_MENU)
    }

    /// The window along the top, as the original has it now.
    pub(super) fn battle_top(&self) -> Option<Top> {
        self.battle_view(Windows::of(self.wram), "", Aspect::Wide).top
    }

    /// What the HD draws over `windows`; `message` is the page the original's message shows.
    pub(super) fn battle_view(
        &self,
        windows: Windows,
        message: &str,
        aspect: Aspect,
    ) -> BattleView {
        let cursor = |address| self.byte(address).unwrap_or(0) & 0x7F;
        // A window being replaced is there with its successor for a frame: the later one is drawn
        let column = if windows.has(Windows::ATTACK) {
            Some(Column::Attack { cursor: cursor(ATTACK_CURSOR) })
        } else if windows.has(Windows::COMMANDS) {
            Some(Column::Commands { cursor: cursor(COMMAND_CURSOR) })
        } else {
            None
        };
        let panel = if windows.has(Windows::TARGETS) {
            match self.targets() {
                UsePhase::Target { foes, cursor } => Some(Panel::Targets { foes, cursor }),
                _ => None,
            }
        } else if windows.has(Windows::MESSAGE) {
            let state = self.byte(d::MESSAGE_STATE).unwrap_or(0);
            // (until the page is under way the words are still the message's before)
            let writing = state & 0x80 != 0 && state != 0x80;
            let text = if writing { message.to_owned() } else { String::new() };
            Some(Panel::Message { text, more: state == 0x83 })
        } else if windows.has(Windows::LIST) {
            Some(Panel::Menu { cursor: self.battle_list_cursor() })
        } else {
            None
        };
        // Pick's list first: it is rebuilt through frames that have the panel's shape
        let top = if windows.has(Windows::PICK) {
            Some(self.pick_list())
        } else if windows.has(Windows::PARTY) {
            Some(self.party_panel())
        } else {
            None
        };
        BattleView { column, panel, top, aspect }
    }

    /// The member of party record `slot`, as the battle shows it: portrayed by its unit.
    fn fighter(&self, slot: u32) -> Option<Member> {
        let record = d::PARTY_RECORDS + slot * RECORD_LENGTH;
        if slot >= RECORDS || self.byte(record + RECORD_FLAGS)? == 0 {
            return None;
        }
        let character = self.byte(record + RECORD_CHARACTER)?;
        let label = self.labels.characters.get(usize::from(character));
        let unit = self.byte(record + RECORD_UNIT)?;
        let faces = &self.labels.unit_faces;
        let face = faces.iter().find(|(of, _)| *of == unit).map_or(unit, |&(_, face)| face);
        // A guest of a battle of chosen fighters is no character: he is named by his unit.
        let unit_name = || self.labels.units.get(usize::from(unit)).cloned();
        Some(Member {
            name: label
                .map(|label| label.name.clone())
                .or_else(unit_name)
                .unwrap_or_else(super::unknown),
            level: self.level_of(character, record)?,
            hp: self.word(record + super::RECORD_HP)?,
            max_hp: self.word(record + super::RECORD_MAX_HP)?,
            ki: self.word(record + super::RECORD_KI)?,
            max_ki: self.word(record + super::RECORD_MAX_KI)?,
            bp: self.bp_of(record)?,
            face: Some(face),
        })
    }

    /// The members of the `count` records from `first`: a list ends at the first one out of use.
    fn fighters(&self, first: u32, count: u32) -> impl Iterator<Item = Member> + '_ {
        (first..first + count).map_while(|slot| self.fighter(slot))
    }

    fn party_panel(&self) -> Top {
        Top::Party(self.fighters(0, FIGHTERS).collect())
    }

    fn pick_list(&self) -> Top {
        let chosen = u32::from(self.word(CHOSEN).unwrap_or(0)) / RECORD_LENGTH;
        let chosen = if chosen < RECORDS { chosen } else { 0 };
        let page = chosen / PAGE;
        let names = (page * PAGE..)
            .zip(self.fighters(page * PAGE, PAGE))
            .map(|(slot, member)| {
                let card = self.byte(d::PARTY_RECORDS + slot * RECORD_LENGTH + RECORD_CARD);
                Choice { name: member.name, done: card.is_some_and(|card| card & 0x80 != 0) }
            })
            .collect();
        let count = (0..RECORDS).map_while(|slot| self.fighter(slot)).count();
        let class = self.byte(d::PARTY_RECORDS + chosen * RECORD_LENGTH + RECORD_CLASS);
        Top::Pick {
            names,
            cursor: (chosen % PAGE) as usize,
            page: page as usize,
            pages: count.div_ceil(PAGE as usize),
            member: self.fighter(chosen).map(|member| (member, class)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::state;
    use ssd_menus::{CharacterLabel, Labels};

    /// Work RAM of a battle with the windows whose top left and top right tiles are at `corners`.
    fn battle(corners: &[(u32, u32, u32)]) -> Vec<u8> {
        let mut wram = vec![0_u8; 0x2_0000];
        wram[(d::CONTEXT_61 - 0x7E_0000) as usize] = 1;
        wram[(d::GAME_MODE - 0x7E_0000) as usize] = BATTLE_MODES[0];
        for &(left, right, row) in corners {
            for (column, tile) in [(left, TOP_LEFT), (right, TOP_RIGHT)] {
                let at = (TILE_MAP - 0x7E_0000 + 2 * (32 * row + column)) as usize;
                wram[at..at + 2].copy_from_slice(&tile.to_le_bytes());
            }
        }
        if corners.iter().any(|&(left, _, row)| (left, row) == (2, 2)) {
            put_tile(&mut wram, 2, TOP_WINDOW_BOTTOM, BOTTOM_LEFT);
        }
        wram
    }

    fn put_tile(wram: &mut [u8], column: u32, row: u32, tile: u16) {
        let at = (TILE_MAP - 0x7E_0000 + 2 * (32 * row + column)) as usize;
        wram[at..at + 2].copy_from_slice(&tile.to_le_bytes());
    }

    #[test]
    fn the_enemys_window_is_not_taken_for_the_partys_panel() {
        // The same top corners, the bottom four rows further down
        let mut wram = battle(&[(2, 29, 2), (2, 9, 19)]);
        assert_eq!(Windows::of(&wram), Windows(Windows::PARTY | Windows::COMMANDS));
        put_tile(&mut wram, 2, TOP_WINDOW_BOTTOM, 0);
        put_tile(&mut wram, 2, 13, BOTTOM_LEFT);
        assert_eq!(Windows::of(&wram), Windows(Windows::COMMANDS));
    }

    #[test]
    fn the_windows_are_read_from_the_tile_map() {
        let commands = (2, 9, 19);
        for (corners, windows) in [
            (vec![commands], Windows::COMMANDS),
            (vec![commands, (2, 9, 23)], Windows::ATTACK),
            (vec![commands, (10, 18, 21)], Windows::COMMANDS | Windows::LIST),
            (vec![commands, (10, 29, 21)], Windows::COMMANDS | Windows::MESSAGE),
            (vec![commands, (2, 9, 23), (14, 29, 17)], Windows::ATTACK | Windows::TARGETS),
            (vec![commands, (2, 11, 2), (14, 25, 17)], Windows::COMMANDS | Windows::ITEMS),
            (vec![(2, 10, 2)], 0),
        ] {
            assert_eq!(Windows::of(&battle(&corners)), Windows(windows), "{corners:?}");
        }
    }

    /// A party record in `slot` of `character` drawn as `unit`.
    fn record(wram: &mut [u8], slot: u32, character: u8, unit: u8, hp: u16, bp: u32) {
        let at = (d::PARTY_RECORDS - 0x7E_0000 + 32 * slot) as usize;
        wram[at] = 0xC0;
        wram[at + 1] = unit;
        wram[at + 2] = 20 + character;
        wram[at + 3..at + 5].copy_from_slice(&hp.to_le_bytes());
        wram[at + 5..at + 7].copy_from_slice(&100_u16.to_le_bytes());
        wram[at + 7..at + 10].copy_from_slice(&bp.to_le_bytes()[..3]);
        wram[at + 0x0A..at + 0x0C].copy_from_slice(&500_u16.to_le_bytes());
        wram[at + 0x0C..at + 0x0E].copy_from_slice(&300_u16.to_le_bytes());
        wram[at + 0x1B] = 2;
        wram[at + 0x1C] = character;
    }

    /// A party of five, in slot order: characters 0 to 4.
    fn five(corners: &[(u32, u32, u32)]) -> Vec<u8> {
        let mut wram = battle(corners);
        for slot in 0..5 {
            record(&mut wram, slot, slot as u8, slot as u8, 100 + slot as u16, 1_000);
        }
        wram
    }

    fn labels() -> Labels {
        let characters = ["Goku", "Gohan", "Piccolo", "Krillin", "Tien"]
            .map(|name| CharacterLabel { name: name.into(), face: Some(0), class: None })
            .to_vec();
        Labels { characters, unit_faces: vec![(1, 160)], ..Labels::default() }
    }

    fn top(wram: &[u8]) -> Option<Top> {
        let labels = labels();
        MenuProbe::new(wram, &labels).battle_view(Windows::of(wram), "", Aspect::Wide).top
    }

    #[test]
    fn the_party_panel_and_the_pick_list_are_told_apart_by_their_frames() {
        let panel = (2, 29, 2);
        assert_eq!(Windows::of(&battle(&[panel])), Windows(Windows::PARTY));
        let mut pick = battle(&[panel]);
        let at = (TILE_MAP - 0x7E_0000 + 2 * (32 * 2 + 10)) as usize;
        pick[at..at + 2].copy_from_slice(&TOP_LEFT.to_le_bytes());
        assert_eq!(Windows::of(&pick), Windows(Windows::PICK));
        // The Item list's first window is not the panel
        assert_eq!(Windows::of(&battle(&[(2, 11, 2)])), Windows(Windows::ITEMS));
    }

    #[test]
    fn picks_list_stays_while_the_original_rebuilds_it_through_the_panels_shape() {
        // Work RAM has only the full-width frame, the picture still has Pick's two windows
        let wram = battle(&[(2, 29, 2)]);
        let labels = labels();
        let windows = Windows::of(&wram).and(Windows(Windows::PICK));
        let view = MenuProbe::new(&wram, &labels).battle_view(windows, "", Aspect::Wide);
        assert!(matches!(view.top, Some(Top::Pick { .. })), "{:?}", view.top);
    }

    #[test]
    fn the_panel_is_every_record_of_the_party_with_its_live_values() {
        let mut wram = five(&[(2, 29, 2)]);
        let Some(Top::Party(rows)) = top(&wram) else { panic!("no panel") };
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, ["Goku", "Gohan", "Piccolo", "Krillin", "Tien"]);
        assert_eq!((rows[1].hp, rows[1].ki, rows[1].bp), (101, 100, 1_000));
        record(&mut wram, 1, 1, 1, 7, 2_000_000);
        // The wide BP of the mod state
        let at = (state::MARKER_AT - 0x7E_0000) as usize;
        wram[at..at + 4].copy_from_slice(&state::MARKER);
        let high = state::record_high(d::PARTY_RECORDS + 32).expect("a party record");
        wram[(state::BLOCK - 0x7E_0000) as usize + high] = 1;
        let Some(Top::Party(rows)) = top(&wram) else { panic!("no panel") };
        assert_eq!((rows[1].hp, rows[1].bp), (7, 2_000_000 + (1 << 24)));
        // Five fighters at the most (the card row's), whatever record follows them
        record(&mut wram, 5, 0, 0, 1, 1);
        assert!(matches!(top(&wram), Some(Top::Party(rows)) if rows.len() == 5));
        // A member who is out (no HP, and the record's second flag cleared) keeps his row
        record(&mut wram, 2, 2, 2, 0, 1_000);
        wram[(d::PARTY_RECORDS - 0x7E_0000) as usize + 64] = 0x80;
        assert!(matches!(top(&wram), Some(Top::Party(rows)) if rows.len() == 5 && rows[2].hp == 0));
        // A party of one
        let mut one = battle(&[(2, 29, 2)]);
        record(&mut one, 0, 0, 0, 1, 1);
        assert!(matches!(top(&one), Some(Top::Party(rows)) if rows.len() == 1));
    }

    #[test]
    fn a_guest_who_is_no_character_is_named_by_his_unit() {
        let mut wram = battle(&[(2, 29, 2)]);
        record(&mut wram, 0, 1, 1, 50, 1_000);
        // The guest of `battle.guest`: character 13, unit 3.
        record(&mut wram, 1, 13, 3, 60, 2_000);
        let mut labels = labels();
        labels.units = ["u0", "u1", "u2", "Champion"].map(String::from).to_vec();
        let view = MenuProbe::new(&wram, &labels).battle_view(Windows::of(&wram), "", Aspect::Wide);
        let Some(Top::Party(rows)) = view.top else { panic!("no panel") };
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, ["Gohan", "Champion"]);
        assert_eq!((rows[1].hp, rows[1].bp), (60, 2_000));
    }

    #[test]
    fn the_pick_list_is_the_page_of_the_chosen_record_with_its_unit_face() {
        let mut wram = five(&[(2, 29, 2), (10, 29, 2)]);
        let chosen = (CHOSEN - 0x7E_0000) as usize;
        // The second member, whose unit has a face of its own; the first has its card already
        wram[chosen] = 32;
        // (by its record, not by the "E" drawn in the list, which a rebuild takes away for some frames)
        wram[(d::PARTY_RECORDS - 0x7E_0000) as usize + 0x18] = 0x80;
        let Some(Top::Pick { names, cursor, page, pages, member }) = top(&wram) else {
            panic!("no pick list")
        };
        let listed: Vec<(&str, bool)> =
            names.iter().map(|one| (one.name.as_str(), one.done)).collect();
        assert_eq!(listed, [("Goku", true), ("Gohan", false), ("Piccolo", false)]);
        assert_eq!((cursor, page, pages), (1, 0, 2));
        let (member, class) = member.expect("the chosen member");
        assert_eq!((member.name.as_str(), member.level, member.face), ("Gohan", 21, Some(160)));
        assert_eq!((member.hp, member.max_hp, member.max_ki, class), (101, 500, 300, Some(2)));
        // The second page; a Super Saiyan's unit is his face
        record(&mut wram, 4, 4, 0x3B, 9, 9);
        wram[chosen] = 4 * 32;
        let Some(Top::Pick { names, cursor, page, member, .. }) = top(&wram) else {
            panic!("no pick list")
        };
        assert_eq!((names.len(), cursor, page), (2, 1, 1));
        assert_eq!(member.and_then(|(member, _)| member.face), Some(0x3B));
    }

    #[test]
    fn the_windows_are_up_after_a_visit_to_the_menus_screens_too() {
        let mut wram = battle(&[(2, 9, 19)]);
        wram[(d::GAME_MODE - 0x7E_0000) as usize] = 0x03;
        assert_eq!(Windows::of(&wram), Windows(Windows::COMMANDS));
    }

    #[test]
    fn a_window_cleared_from_work_ram_is_up_while_the_picture_has_it() {
        let wram = battle(&[]);
        let mut vram = vec![0_u16; 0x8000];
        for (column, tile) in [(2, TOP_LEFT), (9, TOP_RIGHT)] {
            vram[SHOWN_MAP + 32 * 19 + column] = tile;
        }
        assert!(!Windows::of(&wram).any());
        assert_eq!(Windows::shown(&wram, &vram), Windows(Windows::COMMANDS));
    }

    #[test]
    fn outside_a_battles_screen_there_is_no_window() {
        for address in [d::CONTEXT_61, d::GAME_MODE] {
            let mut wram = battle(&[(2, 9, 19)]);
            // No battle, or the fade of an attack (mode 4)
            wram[(address - 0x7E_0000) as usize] = if address == d::GAME_MODE { 0x84 } else { 0 };
            assert!(!Windows::of(&wram).any());
        }
    }
}
