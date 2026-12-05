//! The battle's menus. The original runs them and takes the player's buttons; the HD draws a window of its own over each
//! of the original's ([`ssd_menus::screens::battle`]). Which windows are up is read from the tile maps of them: the one
//! the original builds in work RAM, a few frames before its screen byte says so, and the picture's own, which follows.
//! Only the Menu list is the HD's own screen, with Options and Cheats under the original's three choices
//! (`driver`).

use super::{MenuProbe, SCREEN_BATTLE_COMMAND, SCREEN_BATTLE_MENU};
use crate::data as d;
use ssd_menus::screens::UsePhase;
use ssd_menus::screens::battle::{BattleView, Column, Panel};

/// The tile map of the battle's windows: 32 words a row.
const TILE_MAP: u32 = 0x7E_3000;
/// The same map in the picture's memory, in words.
const SHOWN_MAP: usize = 0x2C00;
/// The tiles of a window's top left and top right corners.
const TOP_LEFT: u16 = 0x2832;
const TOP_RIGHT: u16 = 0x2834;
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

    /// What the HD draws over `windows`; `message` is the page the original's message shows.
    pub(super) fn battle_view(&self, windows: Windows, message: &str, narrow: bool) -> BattleView {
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
        BattleView { column, panel, narrow }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        wram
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
