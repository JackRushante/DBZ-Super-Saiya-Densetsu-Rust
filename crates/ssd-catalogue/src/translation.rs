//! A translation of the game's text, read at run time from a tab-separated file (`<code>.tsv`, such as `zh-hk.tsv`):
//! the Enhanced mode draws it over the original's windows. Nothing of the game's text is held here: the file is the
//! player's, beside the game or in its data folder, and this module only reads it.
//!
//! The file is a header line naming the columns (`key`, `zh`, then any others, such as `note`), and one row per page
//! of a string, name or block. The keys are those of `xtask text-dump` ([`string_key`], [`page_key`]: `str3:0x3E`,
//! `str3:0x3E/p2`, `battle:149`, `unit:0x02`, `object:7`, `help:12`...). In the text a literal `\n` (a backslash and
//! an `n`) is a line break, and the dump's tokens stand for what the game fills in while it runs:
//!
//! | Token | What it is |
//! |---|---|
//! | `{name:1}` to `{name:3}` | the name in the slot of the engine's code `FB`, `FA`, `F9` (a unit, object or attack) |
//! | `{num:1}` to `{num:3}` | the number in the slot of the code `F8`, `F7`, `F6` |
//! | `{phrase:n}` | the inline phrase `n` (code `E0 + n`) |
//! | `{same:KEY}` | the whole text is `KEY`'s (the string is at the address of an earlier one) |
//! | `{auto}`, `{portrait:..}`, `{FC}`, `{tile:..}` | what the engine does by itself: nothing to draw |
//!
//! A row with an empty text, and a key the file does not have, are not translated: the game's own text stays.
//!
//! Each chapter of the data packs numbers the packs' strings from the same first index, so a plain key of a pack's
//! string is another line in each chapter. A row may key a message of a chapter instead: `msg:<chapter>:<id>`, the
//! `id` of the chapter in `chapters.toml` and the `id` of the message in the pack's messages file
//! (`msg:androids:460`), with `/p2`, `/p3`... for the next pages as above. The ids are the pack's own, so the key
//! stays when the pack adds a message. In that chapter's session the row is the text of that page of the message's
//! string, over the plain key of the same page; a page without a `msg:` row keeps its plain key. In the main story and
//! in any other chapter the row has no effect, and neither has a row whose chapter, message or page the session does not have
//! ([`Translation::in_session`]).
//!
//! Before the header, the file may say how its language is presented ([`Header`]): `#name<TAB>...`, the language's
//! name in itself, and `#font<TAB>...`, the font to take first. Any other line that starts with `#` there is a note.

use std::collections::HashMap;
use std::io::BufRead as _;
use std::path::Path;

/// How many `{same:KEY}` links are followed before a text is taken as missing (a loop in the file).
const SAME_HOPS: usize = 8;

/// The entries of `help` (table 0) before table 1 starts on the same words.
const HELP_ENTRIES: u32 = 42;

/// The start of a key that names a message of a chapter: `msg:<chapter>:<id>`.
const MESSAGE_KEY: &str = "msg:";

/// Why a translation file could not be read.
#[derive(Debug, thiserror::Error)]
pub enum TranslationError {
    #[error("reading the translation: {0}")]
    Io(#[from] std::io::Error),
    /// The first line does not name a `key` and a `zh` column.
    #[error("the first line of the translation must name its columns, `key` and `zh` among them")]
    Header,
}

/// The translated texts, by key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Translation {
    rows: HashMap<String, String>,
    /// The rows keyed by a chapter's message (`msg:...`), in the order of the file, until a session reads them
    /// ([`Translation::in_session`]).
    messages: Vec<(String, String)>,
}

impl Translation {
    /// Reads the text of a translation file: its header, then its rows. A row without the `zh` column, or with an
    /// empty text, is left out (the game's own text stays there); a repeated key keeps its last row.
    ///
    /// # Errors
    ///
    /// The header does not name the `key` and `zh` columns.
    pub fn parse(text: &str) -> Result<Self, TranslationError> {
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        let mut lines = text.lines().skip_while(|line| is_header_line(line));
        let Some((key, zh)) = columns(lines.next().unwrap_or("")) else {
            return Err(TranslationError::Header);
        };
        let mut rows = HashMap::new();
        let mut messages = Vec::new();
        for line in lines {
            let fields: Vec<&str> = line.split('\t').collect();
            let (Some(&name), Some(&text)) = (fields.get(key), fields.get(zh)) else { continue };
            let (name, text) = (name.trim(), text.trim_end_matches('\r'));
            if name.starts_with(MESSAGE_KEY) && !text.trim().is_empty() {
                messages.push((name.to_owned(), text.to_owned()));
            } else if !name.is_empty() && !text.trim().is_empty() {
                rows.insert(name.to_owned(), text.to_owned());
            }
        }
        Ok(Self { rows, messages })
    }

    /// The translation as the session of `chapter` reads it (`None`: the main story). `string_of` gives the table and
    /// the index of the string of each message of the session, by the message's id (`None` for an id the session does
    /// not have). Each row `msg:<chapter>:<id>` of this chapter becomes the text of its page of the message's string
    /// (`/p2`...), over the plain key of that page, page by page: a page without a `msg:` row keeps its plain key. Of
    /// two rows of the same page the later is kept. The rows of the other chapters, and those whose message the session
    /// does not have or whose key is not of that form, have no effect: the plain keys read as if they were not there.
    #[must_use]
    pub fn in_session(
        mut self,
        chapter: Option<&str>,
        string_of: impl Fn(u16) -> Option<(u8, u16)>,
    ) -> Self {
        for (key, text) in std::mem::take(&mut self.messages) {
            let Some((of, id, page)) = message_key(&key) else { continue };
            if Some(of) != chapter {
                continue;
            }
            if let Some((table, index)) = string_of(id) {
                self.rows.insert(page_key(&string_key(table, u32::from(index)), page), text);
            }
        }
        self
    }

    /// Reads the translation file at `path`.
    ///
    /// # Errors
    ///
    /// The file cannot be read, or is not a translation ([`Translation::parse`]).
    pub fn read(path: &Path) -> Result<Self, TranslationError> {
        Self::parse(&std::fs::read_to_string(path)?)
    }

    /// The number of keys with a text.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len() + self.messages.len()
    }

    /// Whether no key has a text.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.messages.is_empty()
    }

    /// The text of `key` as the file has it: tokens and literal `\n` included, a `{same:KEY}` row followed to the
    /// row it names. `None` when the file does not translate it.
    #[must_use]
    pub fn text(&self, key: &str) -> Option<&str> {
        let mut text = self.rows.get(key)?.as_str();
        for _ in 0..SAME_HOPS {
            let Some(other) = same_key(text) else { return Some(text) };
            text = self.rows.get(other)?.as_str();
        }
        None
    }
}

/// Whether `line` is a line of the [`Header`] (it starts with `#`), before the line of the columns.
fn is_header_line(line: &str) -> bool {
    line.starts_with('#')
}

/// The places of the `key` and `zh` columns in the line of the columns; `None` when it does not name both.
fn columns(line: &str) -> Option<(usize, usize)> {
    let header: Vec<&str> = line.split('\t').map(str::trim).collect();
    let column = |name: &str| header.iter().position(|&column| column == name);
    Some((column("key")?, column("zh")?))
}

/// What a translation file says of its language in its first lines, before the line of its columns: the language's
/// name in itself (`#name<TAB>繁體中文（香港）`), shown by the first launch's choice and the Options' Language row,
/// and the font to take first (`#font<TAB>NotoSansHK`: the start of a font file's name in the `fonts` folder). Both
/// are optional: without them the app names the language by its code and looks for a font as it always has.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Header {
    /// The `#name` line's text.
    pub name: Option<String>,
    /// The `#font` line's text.
    pub font: Option<String>,
}

impl Header {
    /// The header of the text of a translation file. `None` when the text is not a translation: after the `#`
    /// lines, the next line does not name the `key` and `zh` columns.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        let mut header = Self::default();
        for line in text.lines() {
            if !is_header_line(line) {
                return columns(line).map(|_| header);
            }
            header.read_line(line);
        }
        None
    }

    /// The header of the translation file at `path`, reading only its first lines (up to the line of the columns),
    /// so that the app can list the languages without reading every text. `None` as for [`Header::parse`].
    ///
    /// # Errors
    ///
    /// The file cannot be read.
    pub fn read(path: &Path) -> Result<Option<Self>, TranslationError> {
        let mut text = String::new();
        for line in std::io::BufReader::new(std::fs::File::open(path)?).lines() {
            let line = line?;
            text.push_str(&line);
            text.push('\n');
            if !is_header_line(line.trim_start_matches('\u{FEFF}')) {
                break;
            }
        }
        Ok(Self::parse(&text))
    }

    /// Takes a `#key<TAB>text` line: `#name` and `#font` (any case) with a text are kept, the rest is a note.
    fn read_line(&mut self, line: &str) {
        let Some((key, text)) = line[1..].split_once('\t') else { return };
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        match key.trim().to_ascii_lowercase().as_str() {
            "name" => self.name = Some(text.to_owned()),
            "font" => self.font = Some(text.to_owned()),
            _ => {}
        }
    }
}

/// The key a `{same:KEY}` text names.
fn same_key(text: &str) -> Option<&str> {
    text.trim().strip_prefix("{same:")?.strip_suffix('}')
}

/// The chapter, the message id and the page (0 the first) a `msg:<chapter>:<id>` key names, `/p2`, `/p3`... after it
/// for the next pages; `None` when the key is not of that form (the id is decimal digits, at most 65535).
fn message_key(key: &str) -> Option<(&str, u16, usize)> {
    let (chapter, rest) = key.strip_prefix(MESSAGE_KEY)?.split_once(':')?;
    let (id, page) = match rest.split_once('/') {
        Some((id, page)) => {
            (id, page.strip_prefix('p')?.parse::<usize>().ok().filter(|&p| p >= 2)? - 1)
        }
        None => (rest, 0),
    };
    if !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some((chapter, id.parse().ok()?, page))
}

/// The key of string `index` of the `message_table` value `table` (the engine's coordinates while it writes it:
/// `message_table`, `message_string`), as `xtask text-dump` writes it. Table 0 from index 42 is table 1.
#[must_use]
pub fn string_key(table: u8, index: u32) -> String {
    match table {
        0 if index < HELP_ENTRIES => format!("help:{index}"),
        0 => format!("battle:{}", index - HELP_ENTRIES),
        1 => format!("battle:{index}"),
        2 => format!("str2:0x{index:03X}"),
        3..=7 => format!("str{table}:0x{index:02X}"),
        _ => format!("table{table}:{index}"),
    }
}

/// The key of page `page` (0 the first) of the string of `key`: the first page has the string's key, the next ones
/// `/p2`, `/p3`...
#[must_use]
pub fn page_key(key: &str, page: usize) -> String {
    if page == 0 { key.to_owned() } else { format!("{key}/p{}", page + 1) }
}

/// What the game fills in at a token of a text: the slot of a name, of a number, or an inline phrase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// `{name:n}`, 1 to 3.
    Name(u8),
    /// `{num:n}`, 1 to 3.
    Number(u8),
    /// `{phrase:n}`.
    Phrase(u8),
}

/// A piece of a text: words, a line break, or a slot the game fills in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece<'a> {
    Text(&'a str),
    Break,
    Slot(Slot),
}

/// The pieces of a translated text: the words between the tokens, a [`Piece::Break`] for each `\n` (literal or not)
/// and the slots. The tokens of what the engine does by itself (`{auto}`, `{portrait:..}`, `{FC}`...) give nothing;
/// a `{` that opens no token is a letter.
#[must_use]
pub fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let next = rest.find(['{', '\\', '\n']).unwrap_or(rest.len());
        if next > 0 {
            out.push(Piece::Text(&rest[..next]));
            rest = &rest[next..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("\\n").or_else(|| rest.strip_prefix('\n')) {
            out.push(Piece::Break);
            rest = after;
        } else if let Some((token, after)) = rest.strip_prefix('{').and_then(|r| r.split_once('}'))
            && !token.contains('{')
        {
            out.extend(slot(token).map(Piece::Slot));
            rest = after;
        } else {
            // A lone `{` or `\`: a letter
            let width = rest.chars().next().map_or(1, char::len_utf8);
            out.push(Piece::Text(&rest[..width]));
            rest = &rest[width..];
        }
    }
    out
}

/// The slot a token names (`name:1`, `num:2`, `phrase:0`); `None` for the others.
fn slot(token: &str) -> Option<Slot> {
    let (kind, number) = token.split_once(':')?;
    let number = number.parse::<u8>().ok()?;
    match kind {
        "name" => Some(Slot::Name(number)),
        "num" => Some(Slot::Number(number)),
        "phrase" => Some(Slot::Phrase(number)),
        _ => None,
    }
}

/// The text with its slots filled in by `fill` and its line breaks as `\n` characters, the other tokens left out.
#[must_use]
pub fn render(text: &str, mut fill: impl FnMut(Slot) -> String) -> String {
    let mut out = String::with_capacity(text.len());
    for piece in pieces(text) {
        match piece {
            Piece::Text(words) => out.push_str(words),
            Piece::Break => out.push('\n'),
            Piece::Slot(slot) => out.push_str(&fill(slot)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_follow_the_engine_tables_as_the_dump_writes_them() {
        assert_eq!(string_key(0, 12), "help:12");
        assert_eq!(string_key(0, 42 + 78), "battle:78", "table 0 goes on as table 1");
        assert_eq!(string_key(1, 78), "battle:78");
        assert_eq!(string_key(2, 0x41), "str2:0x041");
        assert_eq!(string_key(3, 0x3E), "str3:0x3E");
        assert_eq!(string_key(7, 6), "str7:0x06");
        assert_eq!(page_key("str3:0x3E", 0), "str3:0x3E");
        assert_eq!(page_key("str3:0x3E", 1), "str3:0x3E/p2");
    }

    #[test]
    fn the_header_names_the_columns_in_any_order() {
        let table = Translation::parse("note\tzh\tkey\nx\t你好\ta:1\n").unwrap();
        assert_eq!(table.text("a:1"), Some("你好"));
        assert!(matches!(Translation::parse("key\tenglish\n"), Err(TranslationError::Header)));
        assert!(matches!(Translation::parse(""), Err(TranslationError::Header)));
    }

    #[test]
    fn the_header_lines_name_the_language_and_its_font_and_the_rows_follow_them() {
        let text = "\u{FEFF}#name\t測試語\n# a note\n#FONT\t MadeUpSans \nkey\tzh\na:1\t你好\n";
        let header = Header::parse(text).expect("a translation");
        assert_eq!(header.name.as_deref(), Some("測試語"));
        assert_eq!(header.font.as_deref(), Some("MadeUpSans"), "any case, trimmed");
        assert_eq!(Translation::parse(text).unwrap().text("a:1"), Some("你好"));
        assert_eq!(Header::parse("key\tzh\n"), Some(Header::default()), "no header: nothing said");
        assert_eq!(Header::parse("#name\t\nkey\tzh\n"), Some(Header::default()), "an empty name");
        assert_eq!(Header::parse("#name\tx\nnote\tthing\n"), None, "not a translation");
        assert_eq!(Header::parse("#name\tx\n"), None, "no columns");
        let row = Translation::parse("key\tzh\n#name\tx\n").unwrap();
        assert_eq!(row.len(), 1, "a `#` line after the columns is a row");
        let path = std::env::temp_dir().join(format!("ssd-header-{}.tsv", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let read = Header::read(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(read.unwrap(), Some(header));
    }

    #[test]
    fn a_same_row_is_followed_and_a_loop_or_a_gap_is_no_text() {
        let text =
            "key\tzh\na\t甲\nb\t{same:a}\nc\t{same:b}\nd\t{same:e}\ne\t{same:d}\nf\t{same:none}\n";
        let table = Translation::parse(text).unwrap();
        assert_eq!(table.text("c"), Some("甲"));
        assert_eq!(table.text("d"), None, "a loop");
        assert_eq!(table.text("f"), None, "the row it names is not translated");
    }

    #[test]
    fn tokens_become_slots_and_the_engines_own_codes_vanish() {
        let parts = pieces("{portrait:01}「{name:1}！」\\n{num:2}點{auto}");
        assert_eq!(
            parts,
            [
                Piece::Text("「"),
                Piece::Slot(Slot::Name(1)),
                Piece::Text("！」"),
                Piece::Break,
                Piece::Slot(Slot::Number(2)),
                Piece::Text("點"),
            ]
        );
        assert_eq!(pieces("a{b"), [Piece::Text("a"), Piece::Text("{"), Piece::Text("b")]);
        assert_eq!(pieces("C:\\x"), [Piece::Text("C:"), Piece::Text("\\"), Piece::Text("x")]);
    }

    #[test]
    fn render_fills_the_slots_and_breaks_the_lines() {
        let filled = render("{name:1}受到{num:1}點傷害！\\n{phrase:0}", |slot| match slot {
            Slot::Name(1) => "悟空".to_owned(),
            Slot::Number(1) => "120".to_owned(),
            Slot::Phrase(0) => "（短語）".to_owned(),
            _ => String::new(),
        });
        assert_eq!(filled, "悟空受到120點傷害！\n（短語）");
    }
}
