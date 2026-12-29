//! The battle window's pages that do not fit it, in the Enhanced picture.
//!
//! The message engine neither wraps a line nor counts the lines (`docs/re/data/text-messages.md`),
//! and some of the battle's English pages are longer than the window: a fourth line is written
//! below its frame, a long line past its right edge. Clearing the page clears the window only, so
//! those letters stay on screen under the next messages. The HD text pass knows where every letter
//! is, so it moves the letters of such a page into the window, wrapped again, and paints over the
//! ones left outside with the tiles the screen has there without them. The game and the Classic picture are not touched.

use crate::font::TextCell;
use std::borrow::Cow;

/// The lines the battle window shows, and the cells of a line from the text's first column to the
/// window's right border.
const LINES: usize = 3;
const INSIDE: usize = 17;
/// The widths a page is wrapped to, the game's own first; the wider one starts one cell to the
/// left, as the first line of a speaker's page does.
const WIDTHS: std::ops::RangeInclusive<usize> = INSIDE..=INSIDE + 1;
/// From one line of the window to the next, in pixels of the original.
const PITCH: i32 = 16;
/// The glyph of a blank cell.
const BLANK: u8 = 0;

/// The page the message engine is writing in the battle window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BattlePage {
    /// The page's lines as the game writes them, one character a cell.
    pub rows: Vec<String>,
    /// The tile map cell of the text's first cell.
    pub column: i32,
    pub row: i32,
}

/// A character of a page at its cell, counted from the text's first column and line.
type Placed = (i32, usize, char);

/// The cells of the lines `rows`, line `n` starting at column `starts(n, length)`.
fn places(rows: &[String], starts: impl Fn(usize, usize) -> i32) -> Vec<Placed> {
    rows.iter()
        .enumerate()
        .flat_map(|(line, row)| {
            let start = starts(line, row.chars().count());
            row.chars()
                .enumerate()
                .filter(|(_, ch)| *ch != ' ')
                .map(move |(cell, ch)| (start + cell as i32, line, ch))
        })
        .collect()
}

fn outside(column: i32, line: usize) -> bool {
    line >= LINES || column >= INSIDE as i32
}

impl BattlePage {
    /// The page's lines wrapped to the window; `None` for a page that fits it, its lines starting
    /// at the columns `starts`, and for one that no width fits.
    fn wrapped(&self, starts: &[i32]) -> Option<Vec<String>> {
        let written = places(&self.rows, |line, _| starts[line]);
        if !written.iter().any(|&(column, line, _)| outside(column, line)) {
            return None;
        }
        let text = self.rows.join(" ");
        WIDTHS.map(|width| wrap(&text, width)).find(|rows| {
            rows.len() <= LINES && rows.iter().all(|row| row.chars().count() <= *WIDTHS.end())
        })
    }
}

/// `text` wrapped at its spaces to lines of `width` cells; a word longer than that has a line of
/// its own.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut rows: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match rows.last_mut() {
            Some(row) if row.chars().count() + 1 + word.chars().count() <= width => {
                row.push(' ');
                row.push_str(word);
            }
            _ => rows.push(word.to_owned()),
        }
    }
    rows
}

/// A tile of the 1x frame to copy over another, both by their top left pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Patch {
    pub to: (i32, i32),
    pub from: (i32, i32),
}

/// A letter seen outside the window, which the game leaves there: its cell and glyph, and the tile
/// that shows what the screen has there without it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stray {
    at: (i32, i32),
    glyph: u8,
    from: (i32, i32),
}

impl Stray {
    fn is(&self, cell: &TextCell) -> bool {
        (self.at, self.glyph) == ((cell.x, cell.y), cell.glyph)
    }
}

/// What the pass keeps from one frame to the next.
#[derive(Debug, Default)]
pub(crate) struct Reflow {
    stray: Vec<Stray>,
}

impl Reflow {
    /// The text cells to draw for a frame: `cells` as the frame of `height` lines shows them, with
    /// the letters of a page that overruns the window moved into it, and the tiles to copy over the
    /// ones it takes from outside. `page` is the page the engine names, if any, `window_x` the
    /// original window's place in the picture and `character` spells a glyph. Outside a battle
    /// (`battle` false) the cells are the frame's and nothing is remembered.
    pub(crate) fn apply<'a>(
        &mut self,
        cells: &'a [TextCell],
        page: Option<&BattlePage>,
        battle: bool,
        window_x: i32,
        height: usize,
        character: &dyn Fn(u8) -> Option<char>,
    ) -> (Cow<'a, [TextCell]>, Vec<Patch>) {
        let mut patches = Vec::new();
        if !battle {
            *self = Self::default();
            return (Cow::Borrowed(cells), patches);
        }
        let mut drawn = None;
        let mut taken = vec![false; cells.len()];
        if let Some(page) = page {
            let left = window_x + 8 * page.column;
            if let Some((top, starts)) = locate(cells, page, left, character)
                && let Some(rows) = page.wrapped(&starts)
            {
                let written = places(&page.rows, |line, _| starts[line]);
                let to = places(&rows, |line, length| {
                    if length > INSIDE {
                        -1
                    } else if line == 0 {
                        starts[0]
                    } else {
                        0
                    }
                });
                let out = drawn.insert(cells.to_vec());
                let mut moved = Vec::new();
                // The cell the last letter found was drawn from: a letter below the picture has
                // no cell, and takes its colours
                let mut model = None;
                let mut all_found = true;
                for ((column, line, ch), (to_column, to_line, _)) in written.into_iter().zip(to) {
                    let at = (left + 8 * column, top + PITCH * line as i32);
                    let found = cells.iter().position(|cell| {
                        (cell.x, cell.y) == at && character(cell.glyph) == Some(ch)
                    });
                    let cell = match found {
                        Some(index) => cells[index],
                        None => {
                            let below = at.1 >= height as i32 && all_found;
                            let glyph = (1..=u8::MAX).find(|&g| character(g) == Some(ch));
                            all_found &= below;
                            match (below, model, glyph) {
                                (true, Some(model), Some(glyph)) => TextCell { glyph, ..model },
                                _ => continue,
                            }
                        }
                    };
                    model = Some(cell);
                    let beyond = outside(column, line);
                    if let Some(index) = found {
                        taken[index] = true;
                        // The border runs down the column, as the blank row under the first line
                        // has it; past it and under the window, the screen is as at the left edge
                        // of the original's window
                        let from = if column == INSIDE as i32 && line < LINES {
                            (cell.x, top + 8)
                        } else {
                            (window_x, cell.y)
                        };
                        let stray = Stray { at, glyph: cell.glyph, from };
                        if beyond && !self.stray.contains(&stray) {
                            self.stray.push(stray);
                        }
                        if (to_column, to_line) == (column, line) {
                            continue;
                        }
                        out[index] = erased(cell, beyond);
                        if beyond {
                            patches.push(Patch { to: at, from });
                        }
                    }
                    moved.push(TextCell {
                        x: left + 8 * to_column,
                        y: top + PITCH * to_line as i32,
                        mask: u64::MAX,
                        ..cell
                    });
                }
                out.append(&mut moved);
            }
        }
        for (index, cell) in cells.iter().enumerate() {
            if !taken[index]
                && let Some(stray) = self.stray.iter().find(|stray| stray.is(cell))
            {
                drawn.get_or_insert_with(|| cells.to_vec())[index] = erased(*cell, true);
                patches.push(Patch { to: stray.at, from: stray.from });
            }
        }
        (drawn.map_or(Cow::Borrowed(cells), Cow::Owned), patches)
    }
}

/// The cell without its letter, in its own background colour; a cell outside the window paints
/// nothing, its tile is copied over.
fn erased(cell: TextCell, outside: bool) -> TextCell {
    TextCell { glyph: BLANK, clear: false, mask: if outside { 0 } else { cell.mask }, ..cell }
}

/// Copies the tiles of `patches` in the pixels of a frame `width` wide; a part of a tile outside
/// the frame is left out.
pub(crate) fn patch<T: Copy>(pixels: &mut [T], width: usize, patches: &[Patch]) {
    let at = |x: i32, y: i32| {
        let inside = usize::try_from(x).ok().filter(|&x| x < width)?;
        let at = usize::try_from(y).ok()? * width + inside;
        (at < pixels.len()).then_some(at)
    };
    let copies: Vec<(usize, usize)> = patches
        .iter()
        .flat_map(|patch| (0..64).map(move |pixel| (patch, pixel % 8, pixel / 8)))
        .filter_map(|(patch, x, y)| {
            Some((at(patch.to.0 + x, patch.to.1 + y)?, at(patch.from.0 + x, patch.from.1 + y)?))
        })
        .collect();
    for (to, from) in copies {
        pixels[to] = pixels[from];
    }
}

/// The screen line of the page's first line, and the column each of its lines starts at: where most
/// of the letters are, near the tile row the engine writes it in (the window's scroll moves it from
/// there). A line starts at the text's first column, or one cell to its left (the first line of a
/// speaker's page).
fn locate(
    cells: &[TextCell],
    page: &BattlePage,
    left: i32,
    character: &dyn Fn(u8) -> Option<char>,
) -> Option<(i32, Vec<i32>)> {
    let shows = |row: &str, start: i32, cell: &TextCell| {
        cell.glyph != BLANK
            && (cell.x - left) % 8 == 0
            && usize::try_from((cell.x - left) / 8 - start)
                .ok()
                .and_then(|at| row.chars().nth(at))
                .is_some_and(|ch| character(cell.glyph) == Some(ch))
    };
    let count = |row: &str, start: i32, y: i32| {
        cells.iter().filter(|cell| cell.y == y && shows(row, start, cell)).count()
    };
    let first = page.rows.first()?;
    let near = 8 * page.row - 32..=8 * page.row + 8;
    // A mosaic can leave thousands of cells near the window. Count both possible
    // starts in one pass instead of searching the whole frame again for every cell.
    let mut scores = vec![[0_usize; 2]; near.clone().count()];
    for cell in cells.iter().filter(|cell| near.contains(&cell.y)) {
        let row = &mut scores[(cell.y - near.start()) as usize];
        row[0] += usize::from(shows(first, 0, cell));
        row[1] += usize::from(shows(first, -1, cell));
    }
    // Of two places with as many matches, the upper line and the first column
    let (_, top) = near
        .zip(scores)
        .map(|(y, [here, left])| (here.max(left), y))
        .filter(|&(found, _)| found > 0)
        .max_by_key(|&(found, y)| (found, -y))?;
    let starts = page
        .rows
        .iter()
        .enumerate()
        .map(|(line, row)| {
            let y = top + PITCH * line as i32;
            if count(row, -1, y) > count(row, 0, y) { -1 } else { 0 }
        })
        .collect();
    Some((top, starts))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page at column 8, row 24, whose glyph codes are the characters' own bytes.
    fn page(rows: &[&str]) -> BattlePage {
        BattlePage { rows: rows.iter().map(|&row| row.to_owned()).collect(), column: 8, row: 24 }
    }

    fn character(glyph: u8) -> Option<char> {
        (glyph != BLANK).then_some(char::from(glyph))
    }

    /// The cells the game shows for `page`: its first line at screen line 182.
    fn cells(page: &BattlePage) -> Vec<TextCell> {
        places(&page.rows, |line, length| -i32::from(line == 0 && length < INSIDE))
            .into_iter()
            .map(|(column, line, ch)| TextCell {
                x: 64 + 8 * column,
                y: 182 + PITCH * line as i32,
                glyph: ch as u8,
                mask: u64::MAX,
                ..TextCell::default()
            })
            .collect()
    }

    /// The letters drawn, line by line from screen line 182, and the screen lines they are on.
    fn read(cells: &[TextCell]) -> Vec<String> {
        let mut letters: Vec<&TextCell> = cells.iter().filter(|cell| cell.glyph != BLANK).collect();
        letters.sort_by_key(|cell| (cell.y, cell.x));
        let mut lines: Vec<(i32, i32, String)> = Vec::new();
        for cell in letters {
            match lines.last_mut() {
                Some((y, x, line)) if *y == cell.y => {
                    if cell.x > *x + 8 {
                        line.push(' ');
                    }
                    line.push(char::from(cell.glyph));
                    *x = cell.x;
                }
                _ => lines.push((cell.y, cell.x, char::from(cell.glyph).to_string())),
            }
        }
        lines.into_iter().map(|(_, _, line)| line).collect()
    }

    #[test]
    fn finding_the_top_line_does_not_search_the_same_row_for_every_cell() {
        let page = page(&["A long sentence"]);
        let mut shown = cells(&page);
        let mut lower = shown.clone();
        for cell in &mut lower {
            cell.y += PITCH;
            cell.x += 8;
        }
        shown.extend(lower);
        let reads = std::cell::Cell::new(0);
        let found = locate(&shown, &page, 64, &|glyph| {
            reads.set(reads.get() + 1);
            character(glyph)
        });
        assert_eq!(found, Some((182, vec![-1])));
        // Two possible columns per cell when finding the row, then again on the chosen row.
        assert!(reads.get() <= 4 * shown.len());
    }

    #[test]
    fn a_fourth_line_is_wrapped_back_into_the_window_and_leaves_nothing_behind() {
        let long = page(&["\"Curse you,", "Kakarotto!", "Let go of me", "now!\""]);
        let shown = cells(&long);
        let mut reflow = Reflow::default();
        let (drawn, _) = reflow.apply(&shown, Some(&long), true, 0, 224, &character);
        assert_eq!(read(&drawn), ["\"Curse you,", "Kakarotto! Let go", "of me now!\""]);
        // The next page clears the window; the fourth line is still in the tile map
        let next = page(&["Raditz is", "immobilized."]);
        let mut left_over = cells(&next);
        left_over.extend(shown.iter().filter(|cell| cell.y == 182 + 3 * PITCH));
        let (drawn, patches) = reflow.apply(&left_over, Some(&next), true, 0, 224, &character);
        assert_eq!(read(&drawn), ["Raditz is", "immobilized."]);
        let under: Vec<_> = patches.iter().map(|patch| (patch.to.1, patch.from)).collect();
        assert_eq!(under, vec![(182 + 3 * PITCH, (0, 182 + 3 * PITCH)); 5], "painted over");
        // Out of the battle nothing is remembered
        let (drawn, _) = reflow.apply(&left_over, None, false, 0, 224, &character);
        assert_eq!(drawn.as_ref(), left_over.as_slice());
    }

    #[test]
    fn a_line_below_the_picture_is_not_lost() {
        let long = page(&["\"Curse you,", "Kakarotto!", "Let go of me", "now!\""]);
        let height = 182 + 3 * PITCH;
        let shown: Vec<_> = cells(&long).into_iter().filter(|cell| cell.y < height).collect();
        let (drawn, _) =
            Reflow::default().apply(&shown, Some(&long), true, 0, height as usize, &character);
        assert_eq!(read(&drawn), ["\"Curse you,", "Kakarotto! Let go", "of me now!\""]);
    }

    #[test]
    fn a_line_past_the_right_edge_is_wrapped_and_a_page_that_fits_is_left_alone() {
        let wide = page(&["\"No way, Raditz!", "If I have to,", "I'll die with you!\""]);
        let mut reflow = Reflow::default();
        let shown = cells(&wide);
        let (drawn, _) = reflow.apply(&shown, Some(&wide), true, 0, 224, &character);
        assert!(drawn.iter().filter(|c| c.glyph != BLANK).all(|c| c.x < 208 && c.y <= 214));
        assert_eq!(read(&drawn).len(), 3);
        let fits = page(&["Raditz is", "immobilized."]);
        let shown = cells(&fits);
        let (drawn, _) = Reflow::default().apply(&shown, Some(&fits), true, 0, 224, &character);
        assert_eq!(drawn.as_ref(), shown.as_slice());
    }

    /// Every page a battle shows fits the window, as written or wrapped by this pass.
    #[test]
    #[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
    fn every_battle_page_of_the_game_fits_or_is_wrapped_into_the_window() {
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        // A `LoROM` address of the image
        let at = |address: usize| (address >> 16 & 0x7F) * 0x8000 + (address & 0x7FFF);
        let word =
            |address: usize| usize::from(rom[at(address)]) | usize::from(rom[at(address) + 1]) << 8;
        // The battle's table is the second of the string tables
        let table = usize::from(rom[at(0x07_8F19) + 2]) << 16 | word(0x07_8F19);
        let (mut affected, mut lost) = (0, Vec::new());
        for string in 0..338 {
            let mut next = at(table & 0xFF_0000 | word(table + 2 * string));
            let (mut rows, mut row, mut portrait) = (Vec::new(), String::new(), false);
            loop {
                let code = rom[next];
                next += 1;
                let end = code == 0xFD || (code == 0xFF && rom[next] == 0xFF);
                if end || code == 0xFE || code == 0xFF {
                    rows.push(std::mem::take(&mut row));
                }
                if end || code == 0xFE {
                    // The longest name of the game's units and a number of five digits
                    let first = -i32::from(portrait);
                    let starts: Vec<i32> =
                        (0..rows.len()).map(|n| if n == 0 { first } else { 0 }).collect();
                    let page = BattlePage { rows: std::mem::take(&mut rows), column: 8, row: 24 };
                    let written = places(&page.rows, |line, _| starts[line]);
                    if written.iter().any(|&(column, line, _)| outside(column, line)) {
                        affected += 1;
                        if page.wrapped(&starts).is_none() {
                            lost.push((string, page.rows));
                        }
                    }
                    if end {
                        break;
                    }
                    (portrait, next) = (false, next + 1);
                    continue;
                }
                match code {
                    0xFF => {}
                    // The portrait and its two operands
                    0xF4 => (portrait, next) = (true, next + 2),
                    0xF9..=0xFB => row.push_str("Chiaotzu"),
                    0xF6..=0xF8 => row.push_str("99999"),
                    0xE0..=0xE7 => row.push_str("phrase"),
                    code => row.push(ssd_catalogue::decode_tile(code).unwrap_or(' ')),
                }
            }
        }
        println!(
            "{affected} battle pages leave the window as written, {} of them cannot be wrapped",
            lost.len()
        );
        assert!(affected > 0);
        // Two pages of story scenes, outside a battle, where the game lays its own text out
        // (`ssd_game::mods`, module `boxes`)
        let lost: Vec<usize> = lost.iter().map(|&(string, _)| string).collect();
        assert_eq!(lost, [119, 243], "pages no width fits");
    }
}
