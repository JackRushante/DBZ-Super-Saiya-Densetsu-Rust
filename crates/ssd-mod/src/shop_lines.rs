//! A shop's own lines, and a shop with nobody in it (`docs/mods/shops.md`, "Own lines"). The original's shop says a fixed set
//! of strings of table 2; a `[shop.lines]` table gives a dialogue message of the pack for any of them. Each such message is
//! made into a string with the ending the original's string has (it waits for A, or it stays up with its two answers), and
//! all of them are one data item of their own (`Family::Triggers`, slot [`SLOT`]), made only for the shops that need it: the
//! shops' item ([`crate::shop`]) is the same with or without.
//!
//! The data item (numbers little-endian): [`BLANK_NAME`] (the name of a shop with no keeper, as the game reads it), then
//! `count:u8` and `count` records of `map:u8`, `object:u8`, `flags:u8` (bit 0: no keeper), `lines:u8`, then `lines` entries of
//! `kind:u8`, `length:u16`, `length` bytes of string.

/// The slot of the item in `Family::Triggers`.
pub const SLOT: u16 = 7;
/// A name of one space.
pub const BLANK_NAME: [u8; 2] = [1, SPACE];
/// The flag of a shop with no keeper.
pub const KEEPERLESS: u8 = 1;
/// The face of the original's shopkeeper, which each of the shop's strings starts with.
pub const KEEPER_FACE: u8 = 0x74;
/// The code of a portrait in a string: two bytes, the code and the face.
pub const FACE_CODE: u8 = 0xF4;

const SPACE: u8 = 0x01;
const BREAK: u8 = 0xFF;
const PAGE: u8 = 0xFE;
const CLOSES: u8 = 0xFD;
/// The most lines of text over the two answers of a question.
const QUESTION_LINES: usize = 2;

/// A line of the shop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LineKind {
    Greeting,
    Buy,
    Sell,
    Price,
    Bought,
    Sold,
    More,
    NoMoney,
    Full,
    Nothing,
    Refused,
    Bye,
}

/// What a line's string does after its words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    /// It waits for A.
    Waits,
    /// It stays up under the shop's list.
    Stays,
    /// It stays up with two answers, `column` cells in.
    Asks { answers: [&'static str; 2], column: usize },
}

impl LineKind {
    pub const ALL: [Self; 12] = [
        Self::Greeting,
        Self::Buy,
        Self::Sell,
        Self::Price,
        Self::Bought,
        Self::Sold,
        Self::More,
        Self::NoMoney,
        Self::Full,
        Self::Nothing,
        Self::Refused,
        Self::Bye,
    ];

    /// The key of `[shop.lines]`.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Greeting => "greeting",
            Self::Buy => "buy",
            Self::Sell => "sell",
            Self::Price => "price",
            Self::Bought => "bought",
            Self::Sold => "sold",
            Self::More => "more",
            Self::NoMoney => "no_money",
            Self::Full => "full",
            Self::Nothing => "nothing",
            Self::Refused => "refused",
            Self::Bye => "bye",
        }
    }

    /// The string of table 2 the original says this line with.
    #[must_use]
    pub fn string(self) -> u16 {
        match self {
            Self::Greeting => 0x48,
            Self::Buy => 0x49,
            Self::Sell => 0x81,
            Self::Price => 0x4A,
            Self::Bought => 0x4C,
            Self::Sold | Self::More => 0x4F,
            Self::NoMoney => 0x4D,
            Self::Full => 0x4B,
            Self::Nothing => 0x4E,
            Self::Refused => 0x12D,
            Self::Bye => 0x50,
        }
    }

    /// The line the original's string `string` of table 2 is, if it is one of the shop's. `selling`: the shop is on its Sell
    /// list ("Anything else?" is one string after a sale and after a purchase).
    #[must_use]
    pub fn of_string(string: u16, selling: bool) -> Option<Self> {
        let found = Self::ALL.into_iter().find(|kind| kind.string() == string)?;
        Some(if found == Self::Sold && !selling { Self::More } else { found })
    }

    /// Whether the line asks a question: it ends with two answers.
    #[must_use]
    pub fn question(self) -> bool {
        matches!(self.ending(), Ending::Asks { .. })
    }

    fn ending(self) -> Ending {
        match self {
            Self::Greeting => Ending::Asks { answers: ["BUY", "SELL"], column: 16 },
            Self::Sold | Self::More => Ending::Asks { answers: ["YES", "NO"], column: 12 },
            Self::Buy | Self::Sell => Ending::Stays,
            _ => Ending::Waits,
        }
    }
}

/// A shop of the item, as [`records`] reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub map: u8,
    pub object: u8,
    pub keeperless: bool,
    /// Each line, with the address of its string and the string's length.
    pub lines: Vec<(LineKind, u32, u16)>,
}

/// A shop to put in the item: its map, its object, whether nobody keeps it, and the string of each of its lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    pub map: u8,
    pub object: u8,
    pub keeperless: bool,
    pub lines: Vec<(LineKind, Vec<u8>)>,
}

/// The data item of `shops` (the layout of the module documentation).
#[must_use]
pub fn encode(shops: &[Built]) -> Vec<u8> {
    let mut bytes = BLANK_NAME.to_vec();
    bytes.push(shops.len() as u8);
    for shop in shops {
        let flags = if shop.keeperless { KEEPERLESS } else { 0 };
        bytes.extend([shop.map, shop.object, flags, shop.lines.len() as u8]);
        for (kind, string) in &shop.lines {
            bytes.push(*kind as u8);
            bytes.extend((string.len() as u16).to_le_bytes());
            bytes.extend(string);
        }
    }
    bytes
}

/// The shops of the item at `item`, read through `read`.
#[must_use]
pub fn records(read: impl Fn(u32) -> u8, item: u32) -> Vec<Record> {
    let mut at = item + BLANK_NAME.len() as u32;
    let count = read(at);
    at += 1;
    let mut shops = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let (map, object, flags, lines) = (read(at), read(at + 1), read(at + 2), read(at + 3));
        at += 4;
        let mut record =
            Record { map, object, keeperless: flags & KEEPERLESS != 0, lines: Vec::new() };
        for _ in 0..lines {
            let kind = read(at);
            let len = u16::from_le_bytes([read(at + 1), read(at + 2)]);
            at += 3;
            if let Some(&kind) = LineKind::ALL.get(usize::from(kind)) {
                record.lines.push((kind, at, len));
            }
            at += u32::from(len);
        }
        shops.push(record);
    }
    shops
}

/// The pages of a compiled string: each page's lines, the portrait's code kept with its line.
fn pages(string: &[u8]) -> Vec<Vec<Vec<u8>>> {
    let mut pages = Vec::new();
    let (mut page, mut line) = (Vec::new(), Vec::new());
    let mut bytes = string.iter().copied();
    while let Some(byte) = bytes.next() {
        match byte {
            FACE_CODE => line.extend([byte].into_iter().chain(bytes.next())),
            BREAK => match bytes.clone().next() {
                Some(BREAK) => break,
                _ => page.push(std::mem::take(&mut line)),
            },
            PAGE => {
                bytes.next();
                page.push(std::mem::take(&mut line));
                pages.push(std::mem::take(&mut page));
            }
            CLOSES => break,
            _ => line.push(byte),
        }
    }
    page.push(line);
    pages.push(page);
    pages
}

/// The string of line `kind` made from the compiled dialogue string `message`. With a `keeper`, a page that names no portrait
/// starts with the keeper's, as the original's do.
///
/// # Errors
///
/// What is wrong with the message for this line.
pub fn string(kind: LineKind, message: &[u8], keeper: bool) -> Result<Vec<u8>, String> {
    let mut pages = pages(message);
    let ending = kind.ending();
    if ending == Ending::Stays && pages.len() > 1 {
        return Err(format!("`{}` stays up under the list: it has one page", kind.key()));
    }
    if keeper {
        for first in pages.iter_mut().filter_map(|page| page.first_mut()) {
            if first.first() != Some(&FACE_CODE) {
                first.splice(0..0, [FACE_CODE, KEEPER_FACE]);
            }
        }
    }
    if let Ending::Asks { answers, column } = ending
        && let Some(last) = pages.last_mut()
    {
        if last.len() > QUESTION_LINES {
            return Err(format!(
                "`{}` asks a question: its last page has at most {QUESTION_LINES} lines",
                kind.key()
            ));
        }
        last.resize(QUESTION_LINES, vec![SPACE]);
        for answer in answers {
            let mut line = vec![SPACE; column];
            let tiles = crate::tables::name_bytes("an answer", answer)
                .map_err(|error| error.to_string())?;
            line.extend(&tiles[1..]);
            last.push(line);
        }
    }
    let mut out =
        pages.iter().map(|page| page.join(&BREAK)).collect::<Vec<_>>().join(&[PAGE, BREAK][..]);
    match ending {
        Ending::Waits => out.extend([BREAK, BREAK]),
        // As in the original's strings: at a fast text speed the engine reads on past `FD`, as far as an `FF`.
        Ending::Stays | Ending::Asks { .. } => out.extend([CLOSES, BREAK, BREAK]),
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(pages: &str) -> Vec<u8> {
        let text = format!("[[message]]\nid = 400\nwindow = \"dialogue\"\npages = {pages}\n");
        crate::text::compile(&text).unwrap().remove(0).string
    }

    #[test]
    fn a_line_that_waits_keeps_its_pages_and_takes_the_keepers_face() {
        let given = message(r#"[["Hi", "there"], ["Bye"]]"#);
        assert_eq!(string(LineKind::Bye, &given, false).unwrap(), given, "no keeper: as written");
        let faced = string(LineKind::Bye, &given, true).unwrap();
        assert_eq!(faced[..2], [FACE_CODE, KEEPER_FACE]);
        assert_eq!(pages(&faced).len(), 2);
        assert!(pages(&faced).iter().all(|page| page[0].starts_with(&[FACE_CODE])), "each page");
        assert_eq!(faced.len(), given.len() + 4);
    }

    #[test]
    fn a_prompt_stays_up_and_a_question_gets_its_answers_on_the_third_and_fourth_line() {
        let given = message(r#"[["Hi"]]"#);
        let body = &given[..given.len() - 2];
        let stays = string(LineKind::Buy, &given, false).unwrap();
        assert_eq!(stays, [body, &[CLOSES, BREAK, BREAK]].concat());
        let asks = string(LineKind::Greeting, &given, false).unwrap();
        let lines = &pages(&asks)[0];
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[1], [SPACE], "a blank second line");
        assert_eq!((lines[2].len(), lines[3].len()), (19, 20), "BUY and SELL, 16 cells in");
        assert!(asks.ends_with(&[CLOSES, BREAK, BREAK]));
        let more = string(LineKind::More, &given, false).unwrap();
        assert_eq!(pages(&more)[0][2].len(), 15, "YES, 12 cells in");
    }

    #[test]
    fn a_message_that_does_not_fit_its_line_is_refused() {
        let three = message(r#"[["a", "b", "c"]]"#);
        assert!(string(LineKind::Greeting, &three, false).unwrap_err().contains("2 lines"));
        assert!(string(LineKind::Bought, &three, false).is_ok());
        let two_pages = message(r#"[["a"], ["b"]]"#);
        assert!(string(LineKind::Sell, &two_pages, false).unwrap_err().contains("one page"));
        assert!(string(LineKind::Greeting, &two_pages, false).is_ok());
    }

    #[test]
    fn each_string_of_the_shop_is_one_line_and_anything_else_has_two() {
        for kind in LineKind::ALL {
            let selling = kind != LineKind::More;
            assert_eq!(LineKind::of_string(kind.string(), selling), Some(kind), "{}", kind.key());
        }
        assert_eq!(LineKind::of_string(0x55, false), None);
    }
}
