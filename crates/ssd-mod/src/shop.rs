//! The shops of a data pack: a `[[shop]]` table of a triggers file makes one object of a pack map a shopkeeper. Talking to it
//! opens the original's shop (the Buy and Sell lists, the price box, the messages) with the pack's own stock, and the pack's
//! own prices. The shops of all the packs of a set are compiled into one data item of the image (`Family::Triggers`, slot 2),
//! which the game's talk hook reads (`ssd_game::mods::shops`).
//!
//! ```toml
//! [[shop]]
//! map = 66                                  # 0 to 127: the map the shopkeeper is on
//! object = 0                                # the shopkeeper: its place in the map's `objects`, from 0
//! portrait = 175                            # optional: the face of the shop's window (otherwise the original's)
//! name = "Clerk"                            # optional: the name the window gives the shopkeeper
//! sells = [                                 # what the shop sells, in the order of the list
//!     { object = 40, price = 30 },          # an object of the game (0 to 39) or of a pack (40 to 127)
//!     { object = 41, price = 80 },
//! ]
//! buys = [                                  # what the shop buys: the party's bag shows only these on the Sell list
//!     { object = 50, price = 5 },
//! ]
//! ```
//!
//! A file may hold either list alone, but the check of a set wants every shop to sell [`MIN_STOCK`] to [`MAX_STOCK`] objects,
//! all of the loot pool ([`crate::loot`]). A price is 1 to 254 Pt (the game's own unit of money). An object may
//! be in both lists with a price for each. Any other key is an error, and an error names the shop by its number in the file,
//! counted from 1.
//!
//! The data item (all numbers little-endian): `count:u8`, then `count` records sorted by map id (the shops of one map keep
//! the order of their packs and files). A record is `map:u8`, `object:u8`, `sells:u8`, `buys:u8`, `portrait:u8` ($FF:
//! none), the name as the game reads it (a length byte, 0 for none, then that many tiles), then `sells` pairs and `buys`
//! pairs of `object:u8`, `price:u8`.

use serde::Deserialize;
use std::fmt;

use crate::shop_lines::LineKind;
use crate::trigger::MAX_MAP;

/// The most shops in a set.
pub const MAX_SHOPS: usize = 64;
/// The most objects in one list: the original keeps the stock of a shop and the bag in 24 entries.
pub const MAX_LIST: usize = 24;
/// What a shop of a checked set sells: at least and at most this many objects ([`crate::check_set`]).
pub const MIN_STOCK: usize = 10;
pub const MAX_STOCK: usize = 20;
/// The highest object id: the game keeps an object in 7 bits of its names and prices.
pub const MAX_OBJECT: u8 = 127;
/// The cheapest and the dearest price: `$FF` is the game's "not for sale".
pub const MIN_PRICE: u8 = 1;
pub const MAX_PRICE: u8 = 254;
/// The length of a record's header.
pub const HEADER_LEN: usize = 5;
/// The portrait byte of a shop that keeps the original's.
pub const NO_PORTRAIT: u8 = 0xFF;

/// An object of a list and its price.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub object: u8,
    pub price: u8,
}

/// One shop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shop {
    pub map: u8,
    /// The shopkeeper's place in the map's objects, from 0.
    pub object: u8,
    /// The face index of the window's portrait; `None`: the original's.
    pub portrait: Option<u8>,
    /// The shopkeeper's name as the game reads it (a length byte, then tiles); `None`: the original's.
    pub name: Option<Vec<u8>>,
    pub sells: Vec<Entry>,
    pub buys: Vec<Entry>,
    /// Its own lines and whether anybody keeps it: not in the shops' item (see [`crate::shop_lines`]).
    pub own: Own,
}

/// What a shop has of its own beside its lists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Own {
    /// `keeper = false`: no face and no name.
    pub keeperless: bool,
    /// The message of the pack for each line it gives (`[shop.lines]`).
    pub lines: Vec<(LineKind, u16)>,
}

/// A triggers file whose shops are refused. Each names the shop by its number, counted from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShopError {
    /// The file's TOML does not parse, or `shop` is not a list of tables.
    File(String),
    /// Shop `index` is refused for `problem`.
    Shop { index: usize, problem: String },
    /// A set has `count` shops, more than [`MAX_SHOPS`].
    Shops { count: usize },
}

impl fmt::Display for ShopError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(message) => write!(f, "the file is not a triggers file: {message}"),
            Self::Shop { index, problem } => write!(f, "shop {index}: {problem}"),
            Self::Shops { count } => {
                write!(f, "the set has {count} shops: at most {MAX_SHOPS} are allowed")
            }
        }
    }
}

impl std::error::Error for ShopError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntry {
    object: i64,
    price: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawShop {
    map: i64,
    object: i64,
    portrait: Option<i64>,
    name: Option<String>,
    keeper: Option<bool>,
    #[serde(default)]
    lines: std::collections::BTreeMap<String, i64>,
    #[serde(default)]
    sells: Vec<RawEntry>,
    #[serde(default)]
    buys: Vec<RawEntry>,
}

fn within(value: i64, low: i64, high: i64) -> bool {
    (low..=high).contains(&value)
}

/// The shops of a triggers file (its `[[shop]]` tables), in the order the file gives them. A file without any has none.
///
/// # Errors
///
/// [`ShopError::File`] if the text is not TOML, and [`ShopError::Shop`] for the first shop that is refused.
pub fn parse(text: &str) -> Result<Vec<Shop>, ShopError> {
    let table: toml::Table =
        toml::from_str(text).map_err(|error| ShopError::File(error.to_string()))?;
    let Some(value) = table.get("shop") else { return Ok(Vec::new()) };
    let toml::Value::Array(items) = value else {
        return Err(ShopError::File("`shop` is not a list of `[[shop]]` tables".into()));
    };
    items.iter().enumerate().map(|(at, item)| parse_shop(at + 1, item)).collect()
}

fn entries(
    refused: &impl Fn(String) -> ShopError,
    name: &str,
    raw: &[RawEntry],
) -> Result<Vec<Entry>, ShopError> {
    if raw.len() > MAX_LIST {
        return Err(refused(format!("`{name}` has {} objects: at most {MAX_LIST}", raw.len())));
    }
    let mut list: Vec<Entry> = Vec::with_capacity(raw.len());
    for entry in raw {
        if !within(entry.object, 0, i64::from(MAX_OBJECT)) {
            return Err(refused(format!(
                "`{name}` names object {}, not 0 to {MAX_OBJECT}",
                entry.object
            )));
        }
        if !within(entry.price, i64::from(MIN_PRICE), i64::from(MAX_PRICE)) {
            return Err(refused(format!(
                "`{name}` gives object {} the price {}, not {MIN_PRICE} to {MAX_PRICE}",
                entry.object, entry.price
            )));
        }
        let object = entry.object as u8;
        if list.iter().any(|earlier| earlier.object == object) {
            return Err(refused(format!("`{name}` names object {object} twice")));
        }
        list.push(Entry { object, price: entry.price as u8 });
    }
    Ok(list)
}

fn parse_shop(index: usize, value: &toml::Value) -> Result<Shop, ShopError> {
    let refused = |problem: String| ShopError::Shop { index, problem };
    let raw: RawShop =
        value.clone().try_into().map_err(|error: toml::de::Error| refused(error.to_string()))?;
    if !within(raw.map, 0, i64::from(MAX_MAP)) {
        return Err(refused(format!("map {} is not 0 to {MAX_MAP}", raw.map)));
    }
    if !within(raw.object, 0, 15) {
        return Err(refused(format!(
            "object {} is not 0 to 15 (a map has 16 objects)",
            raw.object
        )));
    }
    let portrait = match raw.portrait {
        Some(face) if !within(face, 0, i64::from(NO_PORTRAIT) - 1) => {
            return Err(refused(format!("portrait {face} is not 0 to {}", NO_PORTRAIT - 1)));
        }
        face => face.map(|face| face as u8),
    };
    let name = raw
        .name
        .as_deref()
        .map(|name| crate::tables::name_bytes("the shopkeeper", name))
        .transpose()
        .map_err(|error| refused(error.to_string()))?;
    let sells = entries(&refused, "sells", &raw.sells)?;
    let buys = entries(&refused, "buys", &raw.buys)?;
    if sells.is_empty() && buys.is_empty() {
        return Err(refused("a shop needs `sells` or `buys`".into()));
    }
    let keeperless = raw.keeper == Some(false);
    if keeperless && (portrait.is_some() || name.is_some()) {
        return Err(refused("`keeper = false` goes with no `portrait` and no `name`".into()));
    }
    let own = Own { keeperless, lines: own_lines(&refused, &raw.lines)? };
    let (map, object) = (raw.map as u8, raw.object as u8);
    Ok(Shop { map, object, portrait, name, sells, buys, own })
}

/// The lines of `[shop.lines]`, in the order of [`LineKind::ALL`].
fn own_lines(
    refused: &impl Fn(String) -> ShopError,
    raw: &std::collections::BTreeMap<String, i64>,
) -> Result<Vec<(LineKind, u16)>, ShopError> {
    if let Some(key) = raw.keys().find(|key| LineKind::ALL.iter().all(|kind| kind.key() != *key)) {
        let keys = LineKind::ALL.map(LineKind::key).join("`, `");
        return Err(refused(format!("`lines` has no `{key}`: its keys are `{keys}`")));
    }
    let mut lines = Vec::with_capacity(raw.len());
    for kind in LineKind::ALL {
        let Some(&id) = raw.get(kind.key()) else { continue };
        if !within(id, 0, i64::from(crate::text::MAX_ID)) {
            return Err(refused(format!("`lines.{}`: {id} is not a message id", kind.key())));
        }
        lines.push((kind, id as u16));
    }
    Ok(lines)
}

/// The data item of `shops`: the layout of the module documentation, the records sorted by map id (a stable sort).
///
/// # Errors
///
/// [`ShopError::Shops`] for more than [`MAX_SHOPS`] shops.
pub fn encode(shops: &[Shop]) -> Result<Vec<u8>, ShopError> {
    if shops.len() > MAX_SHOPS {
        return Err(ShopError::Shops { count: shops.len() });
    }
    let mut sorted: Vec<&Shop> = shops.iter().collect();
    sorted.sort_by_key(|shop| shop.map);
    let mut bytes = vec![sorted.len() as u8];
    for shop in sorted {
        bytes.extend([shop.map, shop.object, shop.sells.len() as u8, shop.buys.len() as u8]);
        bytes.push(shop.portrait.unwrap_or(NO_PORTRAIT));
        match &shop.name {
            Some(name) => bytes.extend(name),
            None => bytes.push(0),
        }
        for entry in shop.sells.iter().chain(&shop.buys) {
            bytes.extend([entry.object, entry.price]);
        }
    }
    Ok(bytes)
}

/// The shops of an item written by [`encode`], in the item's order; `None` when the bytes are not a whole item.
#[must_use]
pub fn decode(bytes: &[u8]) -> Option<Vec<Shop>> {
    let (&count, mut rest) = bytes.split_first()?;
    let mut shops = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let header = rest.get(..HEADER_LEN)?;
        let (sells, buys) = (usize::from(header[2]), usize::from(header[3]));
        let name_len = usize::from(*rest.get(HEADER_LEN)?);
        let pairs_at = HEADER_LEN + 1 + name_len;
        let name = (name_len > 0).then(|| rest.get(HEADER_LEN..pairs_at).map(<[u8]>::to_vec));
        let body = rest.get(pairs_at..pairs_at + 2 * (sells + buys))?;
        let pairs: Vec<Entry> = body
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| Entry { object: pair[0], price: pair[1] })
            .collect();
        shops.push(Shop {
            map: header[0],
            object: header[1],
            portrait: (header[4] != NO_PORTRAIT).then_some(header[4]),
            name: match name {
                Some(name) => Some(name?),
                None => None,
            },
            sells: pairs[..sells].to_vec(),
            buys: pairs[sells..].to_vec(),
            own: Own::default(),
        });
        rest = &rest[pairs_at + 2 * (sells + buys)..];
    }
    rest.is_empty().then_some(shops)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = r"
[[shop]]
map = 66
object = 2
sells = [{ object = 40, price = 30 }, { object = 1, price = 80 }]
buys = [{ object = 50, price = 5 }]

[[shop]]
map = 65
object = 0
buys = [{ object = 50, price = 6 }]
";

    fn refusal(text: &str) -> String {
        parse(text).unwrap_err().to_string()
    }

    #[test]
    fn a_file_without_shops_has_none_and_the_example_parses() {
        assert_eq!(parse("[[door]]\nmap = 1\n").unwrap(), Vec::new());
        let shops = parse(EXAMPLE).unwrap();
        assert_eq!(shops.len(), 2);
        assert_eq!(
            shops[0],
            Shop {
                map: 66,
                object: 2,
                portrait: None,
                name: None,
                sells: vec![Entry { object: 40, price: 30 }, Entry { object: 1, price: 80 }],
                buys: vec![Entry { object: 50, price: 5 }],
                own: Own::default(),
            }
        );
        assert_eq!(shops[1].sells, Vec::new());
    }

    #[test]
    fn the_item_is_sorted_by_map_and_reads_back() {
        let shops = parse(EXAMPLE).unwrap();
        let bytes = encode(&shops).unwrap();
        assert_eq!(bytes[..5], [2, 65, 0, 0, 1], "two shops, the map 65 first");
        let back = decode(&bytes).expect("a whole item");
        assert_eq!(back, [shops[1].clone(), shops[0].clone()]);
        assert_eq!(decode(&bytes[..bytes.len() - 1]), None, "a short item");
        assert_eq!(decode(&[bytes.clone(), vec![0]].concat()), None, "a long item");
    }

    #[test]
    fn what_is_wrong_is_refused_with_the_shops_number() {
        let bad = |extra: &str| {
            format!(
                "[[shop]]\nmap = 64\nobject = 0\nbuys = [{{ object = 50, price = 5 }}]\n[[shop]]\n{extra}"
            )
        };
        let text = bad("map = 200\nobject = 0\nsells = [{ object = 1, price = 5 }]");
        assert_eq!(refusal(&text), "shop 2: map 200 is not 0 to 127");
        assert!(
            refusal(&bad("map = 1\nobject = 16\nsells = [{ object = 1, price = 5 }]"))
                .starts_with("shop 2: object 16")
        );
        assert!(refusal(&bad("map = 1\nobject = 0")).contains("needs `sells` or `buys`"));
        assert!(
            refusal(&bad("map = 1\nobject = 0\nsells = [{ object = 128, price = 5 }]"))
                .contains("object 128")
        );
        assert!(
            refusal(&bad("map = 1\nobject = 0\nsells = [{ object = 1, price = 0 }]"))
                .contains("price 0")
        );
        assert!(
            refusal(&bad("map = 1\nobject = 0\nsells = [{ object = 1, price = 255 }]"))
                .contains("price 255")
        );
        assert!(refusal(&bad(
            "map = 1\nobject = 0\nsells = [{ object = 1, price = 5 }, { object = 1, price = 6 }]"
        ))
        .contains("twice"));
        assert!(
            refusal(&bad("map = 1\nobject = 0\nsells = [{ object = 1, price = 5 }]\nstock = 1"))
                .starts_with("shop 2:")
        );
        let many = "{ object = 1, price = 5 }, ".repeat(25);
        assert!(
            refusal(&bad(&format!("map = 1\nobject = 0\nsells = [{many}]"))).contains("at most 24")
        );
        assert!(matches!(parse("shop = 3"), Err(ShopError::File(_))));
    }

    #[test]
    fn a_shop_may_name_its_keeper_and_portrait() {
        let text = "[[shop]]
map = 64
object = 0
portrait = 175
name = \"Clerk\"
                    sells = [{ object = 1, price = 5 }]";
        let shops = parse(text).unwrap();
        assert_eq!(shops[0].portrait, Some(175));
        let name = shops[0].name.as_deref().expect("the name's bytes");
        assert_eq!((name[0], name.len()), (5, 6), "a length and five tiles");
        let plain = "[[shop]]
map = 65
object = 0
sells = [{ object = 1, price = 5 }]";
        let both = [shops.clone(), parse(plain).unwrap()].concat();
        assert_eq!(decode(&encode(&both).unwrap()).unwrap(), both);
        assert!(refusal(&text.replace("175", "255")).contains("portrait 255"));
        assert!(refusal(&text.replace("Clerk", "")).contains("name"));
    }

    #[test]
    fn a_shop_may_have_no_keeper_and_lines_of_its_own() {
        let text = "[[shop]]
map = 64
object = 0
keeper = false
sells = [{ object = 1, price = 5 }]
[shop.lines]
bye = 401
greeting = 400
";
        let shops = parse(text).unwrap();
        let lines = vec![(LineKind::Greeting, 400), (LineKind::Bye, 401)];
        assert_eq!(shops[0].own, Own { keeperless: true, lines });
        let plain = Shop { own: Own::default(), ..shops[0].clone() };
        assert_eq!(encode(&shops), encode(&[plain]), "the shops' item does not change");
        let with = |extra: &str| refusal(&text.replace("keeper = false", extra));
        assert!(
            with(
                "keeper = false
portrait = 5"
            )
            .contains("no `portrait`")
        );
        assert!(
            with(
                "keeper = false
name = \"Clerk\""
            )
            .contains("no `portrait`")
        );
        assert!(refusal(&text.replace("bye =", "hello =")).contains("no `hello`"));
        assert!(refusal(&text.replace("401", "20000")).contains("message id"));
    }

    #[test]
    fn a_set_holds_at_most_64_shops() {
        let shop = Shop {
            map: 64,
            object: 0,
            portrait: None,
            name: None,
            sells: vec![Entry { object: 1, price: 5 }],
            buys: Vec::new(),
            own: Own::default(),
        };
        assert!(encode(&vec![shop.clone(); MAX_SHOPS]).is_ok());
        assert_eq!(encode(&vec![shop; MAX_SHOPS + 1]), Err(ShopError::Shops { count: 65 }));
    }
}
