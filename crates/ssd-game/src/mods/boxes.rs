//! Dialogue kept inside its box, in a Remastered run. The engine writes a string as it finds it and has no wrap of its
//! own (`docs/re/data/text-engine.md`), and some of the original's lines are longer than their window: the letters past
//! it are written on the border and, the tile map being 32 cells wide, at the far left of the next row, where clearing
//! the window does not reach them. Classic shows the same, so the fault is in the text: a Remastered run reads a copy of
//! such a string laid out again ([`fit`]), which `super::wrap::redirect` sends the engine to.
//!
//! **The boxes** ([`box_of`]): the cells of a line from the text's first column, and the lines of a page.
//!
//! **The layout** changes only the pages that leave their box, and there as little as it can. A page is taken in
//! paragraphs (a face, a blank line, an opening or a closing quote starts one), so that who speaks and the empty lines
//! stay; from a paragraph's first line that is too wide, its words are filled again, the new lines indented like the ones
//! they continue. A page with too many lines is then filled as one text, and one that is still too long goes on a new page
//! (`FE FF`), which waits for A like the original's. A word wider than the box is split with a hyphen.

/// `message_table` of the battle's messages: in a battle its window is the business of the HD text pass
/// (`ssd_hd`, `reflow`), out of it (a story still) the same window is laid out here.
pub(super) const BATTLE: u8 = 1;

const SPACE: u8 = 0x01;
const HYPHEN: u8 = 0x1C;
const OPEN_QUOTE: u8 = 0x7E;
const CLOSE_QUOTE: u8 = 0x7F;
const END: u8 = 0xFF;
const PAGE: u8 = 0xFE;
const CLOSE: u8 = 0xFD;
const PORTRAIT: u8 = 0xF4;
/// `!`, `?`, `.` and the ellipsis.
const SENTENCE_ENDS: [u8; 4] = [0x3F, 0x3E, 0x7C, 0x40];
/// The tile `00` the original writes where a portrait code was meant (one story page).
const BLACK: u8 = 0x00;
/// The codes a layout does not know: the inline phrases and the engine's other controls.
const UNKNOWN: [std::ops::RangeInclusive<u8>; 3] = [0xE0..=0xE7, 0xF0..=0xF3, 0xF5..=0xF5];

/// A window that shows dialogue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Window {
    /// The cells of a line, from the text's first column to the last inside the border.
    pub width: usize,
    /// The lines of a page.
    pub height: usize,
    /// The bytes of the table's portrait code.
    portrait: usize,
}

/// The window the strings of `message_table` `table` are shown in; `None` for a table that shows no dialogue (the
/// item help, the system lines) or that no message of the game uses (5 and 6).
pub(super) fn box_of(table: u8) -> Option<Window> {
    let (width, height, portrait) = match table {
        // The battle's window, also in the story stills: columns 8 to 24
        BATTLE => (17, 3, 3),
        // The field's dialogue box: from column 9 to 28
        2 => (20, 5, 2),
        // The narration and the townspeople: from column 4 to 28; a fourth line is under the frame
        3 => (25, 3, 2),
        // The box at the right of the dragon: columns 17 to 27
        4 => (11, 11, 2),
        _ => return None,
    };
    Some(Window { width, height, portrait })
}

/// What the name and number slots (`FB`, `FA`, `F9`; `F8`, `F7`, `F6`) fill in, in cells.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Cells {
    pub names: [usize; 3],
    pub numbers: [usize; 3],
}

impl Cells {
    fn of(&self, code: u8) -> usize {
        match code {
            0xF9..=0xFB => self.names[usize::from(0xFB - code)],
            0xF6..=0xF8 => self.numbers[usize::from(0xF8 - code)],
            _ => 1,
        }
    }

    fn text(&self, text: &[u8]) -> usize {
        text.iter().map(|&code| self.of(code)).sum()
    }
}

#[derive(Clone, Default)]
struct Line {
    /// The portrait code and the spaces before the first word, as written.
    head: Vec<u8>,
    /// The line from its first word on.
    text: Vec<u8>,
    portrait: bool,
    /// The spaces of `head`.
    indent: usize,
}

impl Line {
    fn indented(indent: usize, text: Vec<u8>) -> Self {
        Self { head: vec![SPACE; indent], text, portrait: false, indent }
    }

    /// The text without the spaces at its end, which draw nothing.
    fn trimmed(&self) -> &[u8] {
        let end = self.text.iter().rposition(|&code| code != SPACE).map_or(0, |at| at + 1);
        &self.text[..end]
    }

    fn width(&self, cells: &Cells) -> usize {
        match self.trimmed() {
            [] => 0,
            text => self.indent + cells.text(text),
        }
    }
}

/// The pages of a string and what ends it (`FF FF`, or `FD` and what follows).
fn parse(string: &[u8], window: Window) -> Option<(Vec<Vec<Line>>, Vec<u8>)> {
    let (mut pages, mut lines, mut line) = (Vec::new(), Vec::new(), Line::default());
    let mut at = 0;
    while let Some(&code) = string.get(at) {
        match code {
            PORTRAIT if line.text.is_empty() => {
                line.head.extend(string.get(at..at + window.portrait)?);
                line.portrait = true;
                at += window.portrait;
            }
            PORTRAIT => return None,
            SPACE if line.text.is_empty() => {
                line.head.push(SPACE);
                line.indent += 1;
                at += 1;
            }
            END if string.get(at + 1) == Some(&END) => {
                lines.push(line);
                pages.push(lines);
                return Some((pages, string[at..].to_vec()));
            }
            END => {
                lines.push(std::mem::take(&mut line));
                at += 1;
            }
            CLOSE => {
                lines.push(line);
                pages.push(lines);
                return Some((pages, string[at..].to_vec()));
            }
            PAGE => {
                lines.push(std::mem::take(&mut line));
                pages.push(std::mem::take(&mut lines));
                at += 2;
            }
            code if UNKNOWN.iter().any(|codes| codes.contains(&code)) => return None,
            code => {
                line.text.push(code);
                at += 1;
            }
        }
    }
    None
}

/// The lines of a page that draw something: the empty ones at its end do not count.
fn height_of(lines: &[Line]) -> usize {
    lines.iter().rposition(|line| !line.trimmed().is_empty()).map_or(0, |at| at + 1)
}

fn fits(lines: &[Line], window: Window, cells: &Cells) -> bool {
    height_of(lines) <= window.height && lines.iter().all(|line| line.width(cells) <= window.width)
}

/// Whether `line` starts a paragraph after `before`.
fn starts_paragraph(before: &Line, line: &Line) -> bool {
    line.portrait
        || line.trimmed().is_empty()
        || before.trimmed().is_empty()
        || line.text.first() == Some(&OPEN_QUOTE)
        || before.trimmed().last() == Some(&CLOSE_QUOTE)
}

/// Splits a word wider than a line into one with a hyphen that fits `room` cells and the rest: between two equal
/// letters when both halves fit, else as late as it can.
fn split(word: &[u8], room: usize, cells: &Cells) -> (Vec<u8>, Vec<u8>) {
    let width = |at: usize| cells.text(&word[..at]) + 1;
    let double = (2..word.len().saturating_sub(1))
        .rev()
        .find(|&at| word[at - 1] == word[at] && width(at) <= room);
    let at = double.or_else(|| (1..word.len()).rev().find(|&at| width(at) <= room)).unwrap_or(1);
    let mut first = word[..at].to_vec();
    first.push(HYPHEN);
    (first, word[at..].to_vec())
}

/// The words of `paragraph` filled into lines of the window: line `n` keeps the head of the paragraph's line `n`, and a
/// line past them the indent of its last (of a paragraph of one line: its own, one more under an opening quote).
fn refill(paragraph: &[Line], window: Window, cells: &Cells) -> Vec<Line> {
    let Some(first) = paragraph.first() else { return Vec::new() };
    let under = match paragraph {
        [only] => only.indent + usize::from(only.text.first() == Some(&OPEN_QUOTE)),
        _ => paragraph.last().map_or(0, |line| line.indent),
    };
    let head = |n: usize| {
        paragraph.get(n).map_or_else(
            || Line::indented(under, Vec::new()),
            |line| Line { text: Vec::new(), ..line.clone() },
        )
    };
    let mut words: std::collections::VecDeque<Vec<u8>> = paragraph
        .iter()
        .flat_map(|line| line.trimmed().split(|&code| code == SPACE))
        .filter(|_| !first.trimmed().is_empty())
        .map(<[u8]>::to_vec)
        .collect();
    let mut out = Vec::new();
    let mut line = head(0);
    while let Some(word) = words.pop_front() {
        let room = window.width.saturating_sub(line.indent);
        if line.text.is_empty() {
            if cells.text(&word) > room && word.len() > 1 {
                let (start, rest) = split(&word, room, cells);
                line.text = start;
                words.push_front(rest);
            } else {
                line.text = word;
            }
        } else if cells.text(&line.text) + 1 + cells.text(&word) <= room {
            line.text.push(SPACE);
            line.text.extend(word);
        } else {
            out.push(line);
            line = head(out.len());
            words.push_front(word);
        }
    }
    out.push(line);
    out
}

/// A page laid out again, paragraph by paragraph from each one's first line that is too wide.
fn by_paragraph(page: &[Line], window: Window, cells: &Cells) -> Vec<Line> {
    let mut out = Vec::new();
    let mut start = 0;
    for end in 1..=page.len() {
        if end < page.len() && !starts_paragraph(&page[end - 1], &page[end]) {
            continue;
        }
        let paragraph = &page[start..end];
        match paragraph.iter().position(|line| line.width(cells) > window.width) {
            Some(mut from) => {
                let mut filled = refill(&paragraph[from..], window, cells);
                // A word left alone on its line: the line before takes part too
                while from > 0 && filled.len() > 1 && !filled[0].trimmed().contains(&SPACE) {
                    from -= 1;
                    filled = refill(&paragraph[from..], window, cells);
                }
                out.extend_from_slice(&paragraph[..from]);
                out.extend(filled);
            }
            None => out.extend_from_slice(paragraph),
        }
        start = end;
    }
    out
}

/// A page with too many lines, filled from its start: the empty lines go, a face still starts a line of its own.
fn whole(page: &[Line], window: Window, cells: &Cells) -> Vec<Line> {
    let drawn: Vec<Line> = page.iter().filter(|line| !line.trimmed().is_empty()).cloned().collect();
    drawn
        .chunk_by(|_, line| !line.portrait)
        .flat_map(|paragraph| refill(paragraph, window, cells))
        .collect()
}

/// `lines`, more than a page holds, cut into two pages at the end of a sentence, the latest one that leaves both inside
/// the window; `None` when there is no such place, or when more than one face speaks.
fn by_sentence(lines: &[Line], window: Window, cells: &Cells) -> Option<Vec<Vec<Line>>> {
    let first = lines.first()?;
    if lines.iter().skip(1).any(|line| line.portrait) {
        return None;
    }
    let words: Vec<&[u8]> = lines
        .iter()
        .flat_map(|line| line.trimmed().split(|&code| code == SPACE))
        .filter(|word| !word.is_empty())
        .collect();
    let under = lines.get(1).map_or(first.indent, |line| line.indent);
    let filled = |head: Line, words: &[&[u8]]| {
        let text = words.join(&SPACE);
        // The indent of the lines under the first one is the page's own
        let rest = Line { text: Vec::new(), ..head.clone() };
        let mut lines = refill(&[Line { text, ..head }], window, cells);
        for line in lines.iter_mut().skip(1) {
            *line = Line::indented(under.max(rest.indent), std::mem::take(&mut line.text));
        }
        lines
    };
    (1..words.len())
        .rev()
        .filter(|&at| words[at - 1].last().is_some_and(|code| SENTENCE_ENDS.contains(code)))
        .find_map(|at| {
            let start = filled(first.clone(), &words[..at]);
            let rest = filled(Line::indented(under, Vec::new()), &words[at..]);
            let held = |page: &[Line]| fits(page, window, cells);
            (held(&start) && held(&rest)).then(|| vec![start, rest])
        })
}

/// The pages `page` becomes to stay inside the window.
fn lay_out(page: Vec<Line>, window: Window, cells: &Cells) -> Vec<Vec<Line>> {
    if fits(&page, window, cells) {
        return vec![page];
    }
    let mut lines = by_paragraph(&page, window, cells);
    if height_of(&lines) > window.height {
        lines = whole(&page, window, cells);
    }
    lines.truncate(height_of(&lines));
    if lines.len() <= window.height {
        return vec![lines];
    }
    let mut pages = by_sentence(&lines, window, cells)
        .unwrap_or_else(|| lines.chunks(window.height).map(<[Line]>::to_vec).collect());
    // Each page of a speaker starts with the face, as the original's do
    let face: Vec<u8> = lines
        .first()
        .filter(|line| line.portrait)
        .map(|line| line.head.iter().copied().take(window.portrait).collect())
        .unwrap_or_default();
    for line in pages.iter_mut().skip(1).filter_map(|page| page.first_mut()) {
        if !line.portrait && !face.is_empty() {
            line.head.splice(0..0, face.iter().copied());
            line.portrait = true;
        }
    }
    pages
}

/// The string `string` laid out so that every page stays inside `window`, and for each of its pages the page of `string`
/// it comes from; `None` when it already does, or when it holds a code the layout does not know.
pub(super) fn fit(string: &[u8], window: Window, cells: &Cells) -> Option<(Vec<u8>, Vec<u8>)> {
    let (pages, end) = parse(string, window)?;
    if pages.iter().all(|page| fits(page, window, cells)) {
        return None;
    }
    let (origins, pages): (Vec<u8>, Vec<Vec<Line>>) = (0..=u8::MAX)
        .zip(pages)
        .flat_map(|(n, page)| lay_out(page, window, cells).into_iter().map(move |page| (n, page)))
        .unzip();
    let mut out = Vec::with_capacity(string.len() + 8);
    for (n, page) in pages.iter().enumerate() {
        if n > 0 {
            out.extend([PAGE, END]);
        }
        for (k, line) in page.iter().enumerate() {
            if k > 0 {
                out.push(END);
                // An empty line needs a byte, or it would end the string
                if line.head.is_empty() && line.text.is_empty() {
                    out.push(SPACE);
                }
            }
            out.extend(&line.head);
            out.extend(&line.text);
        }
    }
    out.extend(end);
    Some((out, origins))
}

/// The string with the portrait code the original wrote as a black tile (`00 nn 80` before an opening quote, at the
/// start of a battle table page: the face's number and its second operand show as `M0`); `None` when there is none.
pub(super) fn mistyped_portrait(string: &[u8]) -> Option<Vec<u8>> {
    let mut out = string.to_vec();
    let mut found = false;
    for at in 0..string.len().saturating_sub(3) {
        let page_start = at == 0 || (at >= 2 && string[at - 2..at] == [PAGE, END]);
        if page_start && string[at] == BLACK && string[at + 2..at + 4] == [0x80, OPEN_QUOTE] {
            out[at] = PORTRAIT;
            found = true;
        }
    }
    found.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A string as a test writes it: a space is `01`, `"` an opening quote at a word's start and a closing one else,
    /// `^` a portrait code, a newline a line end, `/` a page end, any other character its own byte; the end `FF FF`.
    fn string(text: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut before = ' ';
        for c in text.chars() {
            match c {
                ' ' => bytes.push(SPACE),
                '\n' => bytes.push(END),
                '/' => bytes.extend([PAGE, END]),
                '-' => bytes.push(HYPHEN),
                '^' => bytes.extend([PORTRAIT, 0x09]),
                '"' if matches!(before, ' ' | '\n' | '^') => bytes.push(OPEN_QUOTE),
                '"' => bytes.push(CLOSE_QUOTE),
                c => bytes.push(u8::try_from(c).unwrap()),
            }
            before = c;
        }
        bytes.extend([END, END]);
        bytes
    }

    fn window(width: usize, height: usize) -> Window {
        Window { width, height, portrait: 2 }
    }

    fn fitted(text: &str, width: usize, height: usize) -> Option<Vec<u8>> {
        fit(&string(text), window(width, height), &Cells::default()).map(|(copy, _)| copy)
    }

    #[test]
    fn a_line_past_the_box_goes_down_indented_like_the_others() {
        assert_eq!(
            fitted("^\"Stay\n there!\n make no mistake!\"", 14, 5),
            Some(string("^\"Stay\n there!\n make no\n mistake!\""))
        );
        // A first line alone: the next goes under its words, past the quote
        assert_eq!(fitted("^\"On Earth?\"", 8, 5), Some(string("^\"On\n Earth?\"")));
        assert_eq!(fitted("^\"On Earth?\"", 11, 5), None, "a page that fits is left alone");
    }

    #[test]
    fn who_speaks_and_the_empty_lines_stay() {
        assert_eq!(
            fitted("Dende\n\"I do not know\"\n Huh?\"", 9, 11),
            Some(string("Dende\n\"I do not\n know\"\n Huh?\""))
        );
        assert_eq!(
            fitted("found the seven\n \nbe gone\"", 9, 11),
            Some(string("found the\nseven\n \nbe gone\""))
        );
    }

    #[test]
    fn a_page_with_too_many_lines_is_filled_whole_and_then_split() {
        // Four short lines in a box of three: one text
        assert_eq!(fitted("aa\nbb\ncc\ndd", 8, 3), Some(string("aa bb cc\ndd")));
        // Too much even so: a new page
        assert_eq!(fitted("aaaa bbbb cccc\ndddd", 5, 3), Some(string("aaaa\nbbbb\ncccc/dddd")));
        // The pages that fit are untouched
        assert_eq!(fitted("ab/abcd ef", 4, 3), Some(string("ab/abcd\nef")));
        // The new page starts after a sentence, with the speaker's face
        assert_eq!(fitted("^ab\u{3f} cd ef gh", 5, 2), Some(string("^ab\u{3f}/^cd ef\ngh")));
    }

    #[test]
    fn a_word_is_not_left_alone_on_its_line() {
        assert_eq!(
            fitted("^\"was to\n for evermore!\"", 14, 5),
            Some(string("^\"was to for\n evermore!\""))
        );
    }

    #[test]
    fn a_word_wider_than_the_box_is_split_between_two_equal_letters() {
        assert_eq!(fitted("Disappeared!", 11, 3), Some(string("Disap-\npeared!")));
        assert_eq!(fitted("abcdefgh", 5, 3), Some(string("abcd-\nefgh")));
    }

    #[test]
    fn the_end_of_the_string_and_the_codes_it_does_not_know_are_kept() {
        let mut closing = string("abcd ef");
        closing.truncate(closing.len() - 2);
        closing.extend([CLOSE, END, END]);
        let mut laid = string("abcd\nef");
        laid.truncate(laid.len() - 2);
        laid.extend([CLOSE, END, END]);
        assert_eq!(fit(&closing, window(4, 3), &Cells::default()), Some((laid, vec![0])));
        assert_eq!(fitted("abcd \u{e0}", 3, 3), None);
        assert_eq!(fit(&[], window(4, 3), &Cells::default()), None);
    }

    #[test]
    fn each_page_says_which_page_it_comes_from() {
        // The first page needs two, the second stays as it is.
        let fitted = fit(&string("ab cd ef/gh"), window(2, 2), &Cells::default());
        assert_eq!(fitted, Some((string("ab\ncd/ef/gh"), vec![0, 0, 1])));
    }

    #[test]
    fn a_name_takes_the_cells_of_the_name() {
        let cells = Cells { names: [6, 0, 0], numbers: [0; 3] };
        let message = [0xFB, SPACE, b'a', b'b', END, END];
        assert_eq!(
            fit(&message, window(8, 3), &cells),
            Some((vec![0xFB, END, b'a', b'b', END, END], vec![0]))
        );
        assert_eq!(fit(&message, window(9, 3), &cells), None);
    }

    #[test]
    fn a_portrait_written_as_a_black_tile_is_a_portrait() {
        let typed = [b'a', PAGE, END, BLACK, 0x0F, 0x80, OPEN_QUOTE, b'b', END, END];
        let mut fixed = typed;
        fixed[3] = PORTRAIT;
        assert_eq!(mistyped_portrait(&typed), Some(fixed.to_vec()));
        assert_eq!(mistyped_portrait(&fixed), None);
        assert_eq!(mistyped_portrait(&[BLACK, BLACK, BLACK, BLACK, END, END]), None);
    }
}
