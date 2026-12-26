//! The game's tables as the battery-save tools use them, and the party records the game builds from them: the record of a
//! character at a level (the battle power and KI of every row up to the level added, the rest from the row of the level), and the
//! record of a character whose stats come from a unit row. `save-edit` (xtask) and the chapters of a data pack (`ssd_mod::chapter`)
//! both build their records here, so the two give the same bytes. Docs: `docs/re/data/characters.md`, `save-format.md`.
//! A chapter's tables are those of the image its packs make ([`Game::with_image`]): their level rows, and the levels past the
//! game's table that `free_progression`'s `level_cap` gives.

use crate::characters::LEVEL_ROW;
use crate::{Catalogue, Character, Enemy, LevelRow, RomView};
use anyhow::{Context, bail};
use ssd_menus::levels::{Anchor, CHAPTER_LEVEL, ChapterLevels, Point, RECORD_LEVEL_MAX, curve_exp};
use ssd_menus::saveedit::Wide;
use ssd_mod::Family;
use ssd_mod::chapter::{Floor, Grown, Tables};
use ssd_save::{Item, Record};
use std::collections::{BTreeMap, BTreeSet};

/// The characters `level_cap` extends: those with a level table of the game's (Goku to Vegeta).
const EXTENDED_IDS: u8 = 8;

/// The game's tables the named fields need.
pub struct Game {
    pub catalogue: Catalogue,
    /// The attribute byte of each object id (`item_attributes`).
    item_attributes: Vec<u8>,
    /// The attribute byte of each new object of a set of data packs.
    pack_attributes: BTreeMap<u8, u8>,
    /// The characters whose level rows are a data pack's.
    pack_rows: BTreeSet<u8>,
    /// The level cap of the packs' `free_progression`, which extends the game's own levels.
    level_cap: Option<u16>,
    /// The level a chapter's party starts at, when the image is a chapter's session: with the level cap, the curve of a
    /// character capped below it goes on from the row of that level.
    chapter_start: Option<u8>,
    /// The caps past 100 of the packs' level rows, by character.
    wide_caps: BTreeMap<u8, u16>,
    /// The rules of the chapter's levels from 48 on, when its `free_progression` gives them.
    rules: Option<ChapterLevels>,
}

impl Game {
    /// The tables from a catalogue and the item attribute bytes.
    #[must_use]
    pub fn new(catalogue: Catalogue, item_attributes: Vec<u8>) -> Self {
        Self {
            catalogue,
            item_attributes,
            pack_attributes: BTreeMap::new(),
            pack_rows: BTreeSet::new(),
            level_cap: None,
            chapter_start: None,
            wide_caps: BTreeMap::new(),
            rules: None,
        }
    }

    /// These tables as the image `image` of a set of data packs has them (`ssd_mod::build`): the level rows and the cap a
    /// pack gives a character, and the `level_cap` of `free_progression`. An image without packs changes nothing.
    #[must_use]
    pub fn with_image(mut self, image: &[u8]) -> Self {
        let Ok(view) = RomView::new(image) else { return self };
        let read = |address: u32| view.u8(address).unwrap_or(0);
        for character in &mut self.catalogue.characters {
            let id = u16::from(character.id);
            let Some(at) = ssd_mod::find(read, Family::LevelRows, id) else { continue };
            character.levels = (1..=ssd_mod::chapter::MAX_LEVEL)
                .zip(0_u32..)
                .map(|(level, index)| {
                    let start = at + index * LEVEL_ROW as u32;
                    LevelRow::parse(level, &std::array::from_fn(|k| read(start + k as u32)))
                })
                .collect();
            if let Some(cap) = ssd_mod::find(read, Family::LevelCap, id) {
                character.level_cap = read(cap);
            }
            if let Some(at) = ssd_mod::find(read, Family::LevelCapWide, id) {
                let cap = u16::from_le_bytes([read(at), read(at + 1)]);
                self.wide_caps.insert(character.id, cap);
            }
            self.pack_rows.insert(character.id);
        }
        self.level_cap = ssd_game::mods::level_cap_in(read);
        self.chapter_start = ssd_mod::find(read, Family::ChapterStart, 0).map(read);
        self.rules = ssd_game::mods::chapter_levels_in(read);
        self
    }

    /// The pack's `level_cap` when it extends the levels of `character`: one of the game's own level tables.
    fn extension(&self, character: &Character) -> Option<u16> {
        self.level_cap.filter(|_| {
            character.id < EXTENDED_IDS
                && !character.levels.is_empty()
                && !self.pack_rows.contains(&character.id)
        })
    }

    /// The level a chapter's curve of `character` goes on from, when it is not the character's own cap
    /// ([`Game::chapter_start`], with the extension).
    fn chapter_curve(&self, character: &Character) -> Option<u8> {
        self.chapter_start.filter(|&start| {
            self.extension(character).is_some()
                && character.level_cap < start
                && usize::from(start) <= character.levels.len()
        })
    }

    /// These tables with the new objects of a set of data packs, each as its id and attribute byte: what a chapter's start
    /// items may name besides the game's.
    #[must_use]
    pub fn with_objects(mut self, objects: impl IntoIterator<Item = (u8, u8)>) -> Self {
        self.pack_attributes.extend(objects);
        self
    }

    /// Reads the tables from the ROM image.
    ///
    /// # Errors
    ///
    /// The ROM is not a valid image.
    pub fn from_rom(rom: &[u8]) -> anyhow::Result<Self> {
        let catalogue = Catalogue::from_rom(rom).context("reading the catalogue")?;
        let view = RomView::new(rom).context("the ROM image")?;
        let item_attributes = view
            .slice(ssd_game::data::ITEM_ATTRIBUTES, ssd_game::data::ITEM_ATTRIBUTES_SIZE as usize)
            .context("the item attribute table")?
            .to_vec();
        Ok(Self::new(catalogue, item_attributes))
    }

    /// A character by name (any case) or by id.
    /// # Errors
    ///
    /// `spec` is neither a character id nor the name of a character.
    pub fn character(&self, spec: &str) -> anyhow::Result<&Character> {
        let found = match spec.parse::<usize>() {
            Ok(id) => self.catalogue.characters.get(id),
            Err(_) => self
                .catalogue
                .characters
                .iter()
                .find(|c| c.name.trimmed().eq_ignore_ascii_case(spec)),
        };
        found.with_context(|| {
            let names: Vec<&str> =
                self.catalogue.characters.iter().map(|c| c.name.trimmed()).collect();
            format!("no character `{spec}` (ids 0 to 11 or {})", names.join(", "))
        })
    }

    /// A record for a character with no level table, from its unit row.
    /// # Errors
    ///
    /// The character's unit row is not in the unit table.
    pub fn unit_record(&self, character: &Character, join_order: u8) -> anyhow::Result<Record> {
        let unit = character.fixed_stats_unit.unwrap_or(character.unit_id);
        let enemy = self
            .catalogue
            .enemies
            .get(usize::from(unit))
            .with_context(|| format!("unit {unit} is not in the unit table"))?;
        let mut record = Record::blank();
        record.set_flags(0xC0);
        record.set_unit_id(character.unit_id);
        record.set_character_id(character.id);
        record.0[0x17] = enemy.unknown_09;
        record.0[0x1B] = join_order;
        set_from_unit(&mut record, enemy);
        Ok(record)
    }

    /// An item by object id, or by name (any case, without the quotes some names have): the
    /// first object of that name, or the Nth with a suffix `#N` (the table has two `Turtle`s).
    /// The attribute byte is the one the game keeps for the object.
    /// # Errors
    ///
    /// `spec` names no object, or the object has no attribute byte.
    pub fn item(&self, spec: &str) -> anyhow::Result<Item> {
        let id = match spec.parse::<u8>() {
            Ok(id) => id,
            Err(_) => {
                let (text, nth) = match spec.split_once('#') {
                    Some((text, n)) => (
                        text,
                        n.trim()
                            .parse::<usize>()
                            .map_err(|_| anyhow::anyhow!("`{spec}`: `{n}` is not a number"))?
                            .max(1),
                    ),
                    None => (spec, 1),
                };
                self.catalogue
                    .items
                    .iter()
                    .filter(|i| i.name.trimmed().trim_matches('"').eq_ignore_ascii_case(text))
                    .nth(nth - 1)
                    .with_context(|| format!("no object called `{spec}`"))?
                    .id
            }
        };
        let attr = *self
            .item_attributes
            .get(usize::from(id))
            .with_context(|| format!("object id {id} is not in the item attribute table"))?;
        Ok(Item { id, attr })
    }
}

/// The attribute byte of `object`: the table's (`original`), or the set's for a new object.
fn attribute_of(original: &[u8], packs: &BTreeMap<u8, u8>, object: u8) -> Result<u8, String> {
    original
        .get(usize::from(object))
        .or_else(|| packs.get(&object))
        .copied()
        .ok_or_else(|| format!("object {object} is not in the item attribute table"))
}

/// The values of a record at `level`, the way the game builds one: the battle power and KI of
/// every row up to the level added, the rest taken from the row of the level.
pub struct Stats {
    pub bp: u32,
    pub max_hp: u16,
    pub max_ki: u16,
    pub exp: u32,
    pub byte_0e: u8,
}

/// The values of a record at `level` for `character` (see [`Stats`]).
///
/// # Errors
///
/// The character has no level table, or `level` is not one of its rows.
pub fn stats_at(character: &Character, level: u8) -> anyhow::Result<Stats> {
    if character.levels.is_empty() {
        bail!(
            "{} has no level table (its stats come from a unit row): set its fields one by one",
            character.name.trimmed()
        );
    }
    let rows = &character.levels[..usize::from(level).min(character.levels.len())];
    let Some(last) =
        rows.last().filter(|_| level >= 1 && usize::from(level) <= character.levels.len())
    else {
        bail!(
            "{}: level {level} is not between 1 and {}",
            character.name.trimmed(),
            character.levels.len()
        );
    };
    Ok(Stats {
        bp: rows.iter().map(|r| r.bp_gain).sum(),
        max_hp: last.max_hp,
        max_ki: rows.iter().map(|r| r.ki_gain).sum(),
        exp: last.exp_start,
        byte_0e: last.unknown_0a,
    })
}

/// Puts the stats of the unit row `enemy` in `record` (HP and KI full): the way the game builds the
/// records of the characters that have no level table (Nail, Tsumuri and Maima).
fn set_from_unit(record: &mut Record, enemy: &Enemy) {
    record.set_level(enemy.level);
    record.set_bp(enemy.bp);
    record.set_max_hp(enemy.hp);
    record.set_hp(enemy.hp);
    record.set_max_ki(enemy.ki);
    record.set_ki(enemy.ki);
    record.set_byte_0e(enemy.unknown_0a);
}

/// Puts the stats of `level` in `record` (HP and KI full).
/// # Errors
///
/// `level` is not one of the character's rows (see [`stats_at`]).
pub fn set_level(record: &mut Record, character: &Character, level: u8) -> anyhow::Result<()> {
    let stats = stats_at(character, level)?;
    record.set_level(level);
    record.set_bp(stats.bp);
    record.set_max_hp(stats.max_hp);
    record.set_hp(stats.max_hp);
    record.set_max_ki(stats.max_ki);
    record.set_ki(stats.max_ki);
    record.set_exp(stats.exp);
    record.set_byte_0e(stats.byte_0e);
    Ok(())
}

/// A record for a character who joins at `level`. Bytes the game sets that this does not
/// decode: `+17` is 30 in every record seen, `+1B` is 1, 2 and 3 for Goku, Piccolo and Vegeta
/// (the order they join in: `join_order` is used), and `+14` to `+16` start at zero.
/// # Errors
///
/// `level` is not one of the character's rows, or the character has no level table.
pub fn new_record(character: &Character, level: u8, join_order: u8) -> anyhow::Result<Record> {
    let mut record = Record::blank();
    record.set_flags(0xC0);
    record.set_unit_id(character.unit_id);
    record.set_character_id(character.id);
    record.0[0x17] = 0x1E;
    record.0[0x1B] = join_order;
    set_level(&mut record, character, level)?;
    Ok(record)
}

/// The values of level `from` of `character`'s table, which a curve of `level_cap` goes on from: the game's own cap, or a
/// chapter's start.
fn anchor_of(character: &Character, from: u8) -> anyhow::Result<Anchor> {
    let base = stats_at(character, from)?;
    Ok(Anchor {
        level: u16::from(from),
        bp: u64::from(base.bp),
        ki: u64::from(base.max_ki),
        max_hp: u64::from(base.max_hp),
        exp: u64::from(base.exp),
        byte_0e: u64::from(base.byte_0e),
    })
}

/// A member past the game's own table, as the game's level-up hooks build one with `level_cap` (`ssd_menus::levels`): the values
/// of the curve from the game's cap of the character, the record's level byte stopping at 99. With `from`, a chapter's curve
/// ([`Game::chapter_curve`]): the BP, HP, KI and byte `$0E` go on from the row of that level, and the EXP stays the cap's
/// curve's. With a chapter's `rules` the battle power of that curve is the character's share, and the EXP is the one
/// curve's.
fn extended_record(
    character: &Character,
    level: u16,
    from: Option<u8>,
    rules: Option<ChapterLevels>,
    join_order: u8,
) -> anyhow::Result<Grown> {
    let own = anchor_of(character, character.level_cap)?;
    let mut base = match from {
        Some(from) => anchor_of(character, from)?,
        None => own,
    };
    if let Some(rules) = rules {
        base = base.with_bp_percent(rules.bp_percent_of(character.id));
    }
    let mut point = base.at(level);
    point.exp = match rules {
        Some(rules) => curve_exp(rules.exp_at_48, level),
        None => own.at(level).exp,
    };
    let record = new_record(character, character.level_cap, join_order)?;
    Ok(at_point(record, point))
}

/// `record` with the values of `point`, the level's byte stopping at 99 and what the record cannot hold in the wide parts.
fn at_point(mut record: Record, point: Point) -> Grown {
    let byte = point.level.min(u16::from(RECORD_LEVEL_MAX)) as u8;
    let ki = u16::try_from(point.ki).unwrap_or(u16::MAX);
    record.set_level(byte);
    record.set_bp((point.bp & 0xFF_FFFF) as u32);
    record.set_max_hp(point.max_hp);
    record.set_hp(point.max_hp);
    record.set_max_ki(ki);
    record.set_ki(ki);
    record.set_byte_0e(point.byte_0e);
    let wide = Wide {
        level: if point.level > u16::from(byte) { point.level } else { 0 },
        exp_high: 0,
        bp_high: u16::try_from(point.bp >> 24).unwrap_or(u16::MAX),
    };
    Grown { record, wide }.with_exp(point.exp)
}

/// The anchor of all of `character`'s rows: what a pack's table with a cap past it goes on from.
fn rows_anchor(character: &Character) -> Option<Anchor> {
    Anchor::of_rows(character.levels.iter().map(|row| {
        let (bp, exp) = (u64::from(row.bp_gain), u64::from(row.exp_start));
        (bp, exp, row.max_hp, u64::from(row.ki_gain), row.unknown_0a)
    }))
}

impl Tables for Game {
    fn levels(&self, character: u8) -> Result<(u16, u16), String> {
        let character =
            self.character(&character.to_string()).map_err(|error| format!("{error:#}"))?;
        if character.levels.is_empty() {
            let level = u16::from(
                self.unit_record(character, 1).map_err(|error| format!("{error:#}"))?.level(),
            );
            return Ok((level, level));
        }
        let rows = u16::try_from(character.levels.len()).unwrap_or(u16::MAX);
        let highest = match self.extension(character) {
            Some(cap) => cap,
            None if self.pack_rows.contains(&character.id) => self
                .wide_caps
                .get(&character.id)
                .copied()
                .unwrap_or_else(|| rows.min(u16::from(character.level_cap))),
            None => rows,
        };
        Ok((1, highest))
    }

    fn record(&self, character: u8, level: u16, join_order: u8) -> Result<Grown, String> {
        let character =
            self.character(&character.to_string()).map_err(|error| format!("{error:#}"))?;
        let own = |record| Grown { record, wide: Wide::default() };
        if character.levels.is_empty() {
            // The stats of a unit row: the level is the unit's, not a choice.
            let record =
                self.unit_record(character, join_order).map_err(|error| format!("{error:#}"))?;
            if u16::from(record.level()) != level {
                return Err(format!(
                    "{} takes its stats from its unit row (level {}): the level cannot be {level}",
                    character.name.trimmed(),
                    record.level()
                ));
            }
            return Ok(own(record));
        }
        let over = |cap: u16| {
            format!("{}: level {level} is over the level cap {cap}", character.name.trimmed())
        };
        let on_curve = self.rules.filter(|_| level >= CHAPTER_LEVEL);
        if let Some(cap) = self.extension(character)
            && (level > u16::from(character.level_cap) || on_curve.is_some())
        {
            if level > cap {
                return Err(over(cap));
            }
            let from = self
                .chapter_curve(character)
                .filter(|&from| level >= u16::from(from))
                .or_else(|| on_curve.map(|_| CHAPTER_LEVEL as u8));
            return extended_record(character, level, from, on_curve, join_order)
                .map_err(|error| format!("{error:#}"));
        }
        let wide = self.wide_caps.get(&character.id).copied();
        if let Some(cap) = wide
            && level > cap
        {
            return Err(over(cap));
        }
        // A pack's table with a cap past its rows: past the last row its law, and the byte stops at 99.
        let grown = match wide.filter(|_| level > u16::from(RECORD_LEVEL_MAX)) {
            Some(_) => {
                let rows = u16::try_from(character.levels.len()).unwrap_or(u16::MAX);
                let last = u8::try_from(level.min(rows)).unwrap_or(u8::MAX);
                let record = new_record(character, last, join_order)
                    .map_err(|error| format!("{error:#}"))?;
                let point = if level > rows {
                    rows_anchor(character).ok_or_else(|| over(rows))?.at(level)
                } else {
                    let stats = anchor_of(character, last).map_err(|error| format!("{error:#}"))?;
                    stats.at(level)
                };
                at_point(record, point)
            }
            None => new_record(character, u8::try_from(level).unwrap_or(u8::MAX), join_order)
                .map(own)
                .map_err(|error| format!("{error:#}"))?,
        };
        Ok(match self.exp_start(level) {
            Some(exp) => grown.with_exp(exp),
            None => grown,
        })
    }

    fn floor(&self, character: u8, level: u16) -> Result<Option<Floor>, String> {
        let found = self.character(&character.to_string()).map_err(|error| format!("{error:#}"))?;
        let curve = self.chapter_curve(found).is_some_and(|from| level >= u16::from(from));
        // A character with a share of the battle power: that much of it at least, its HP and KI as they are.
        let share = self.rules.is_some_and(|rules| rules.bp_percent_of(found.id) != 100)
            && self.extension(found).is_some()
            && level >= CHAPTER_LEVEL;
        if !curve && !share {
            return Ok(None);
        }
        // The chapter's curve at the level: what a new start there gives.
        let grown = Tables::record(self, character, level, 1)?;
        let bp = u64::from(grown.wide.bp_high) << 24 | u64::from(grown.record.bp());
        let (max_hp, max_ki) =
            if curve { (grown.record.max_hp(), grown.record.max_ki()) } else { (0, 0) };
        Ok(Some(Floor { bp, max_hp, max_ki }))
    }

    fn exp_start(&self, level: u16) -> Option<u64> {
        self.rules.filter(|_| level >= CHAPTER_LEVEL).map(|rules| curve_exp(rules.exp_at_48, level))
    }

    fn item_attribute(&self, object: u8) -> Result<u8, String> {
        attribute_of(&self.item_attributes, &self.pack_attributes, object)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_items_attribute_is_the_tables_or_the_sets_objects() {
        let packs = BTreeMap::from([(41, 0x92)]);
        let original = [0xC8; 40];
        assert_eq!(attribute_of(&original, &packs, 41), Ok(0x92));
        assert_eq!(attribute_of(&original, &packs, 0), Ok(0xC8));
        assert!(attribute_of(&original, &packs, 40).is_err(), "an id the set does not give");
    }

    /// One character with a table of 48 rows (BP 100 a level, EXP 10 x the level, HP 50 + the level, KI 4), the game's cap
    /// 47, and one whose stats are those of unit 0 (level 30).
    fn two_characters() -> Game {
        let rows = (1..=48_u8)
            .map(|level| crate::LevelRow {
                level,
                bp_gain: 100,
                exp_start: 10 * u32::from(level),
                max_hp: 50 + u16::from(level),
                ki_gain: 4,
                unknown_0a: 1,
            })
            .collect();
        let name = |text: &str| crate::Name { tiles: Vec::new(), text: text.to_owned() };
        let character = |id: u8, levels, fixed_stats_unit| Character {
            id,
            name: name("A"),
            unit_id: id,
            levels,
            fixed_stats_unit,
            level_cap: 47,
        };
        let unit = Enemy {
            id: 0,
            name: name("U"),
            level: 30,
            hp: 1,
            bp: 1,
            ki: 1,
            exp_reward: 0,
            commands: Vec::new(),
            unknown_00: 0,
            unknown_09: 0,
            unknown_0a: 0,
            unknown_0d: 0,
        };
        let catalogue = Catalogue {
            characters: vec![character(0, rows, None), character(1, Vec::new(), Some(0))],
            guest: crate::Name::default(),
            enemies: vec![unit],
            encounters: Vec::new(),
            cards: crate::CardRules::from_table([0; 32]),
            attacks: Vec::new(),
            items: Vec::new(),
        };
        Game::new(catalogue, Vec::new())
    }

    /// The image of a pack of the one data file `text`, listed under `[[kind]]`.
    fn image_of(kind: &str, entry: &str, text: &str) -> Vec<u8> {
        let dir = tempfile::tempdir().unwrap();
        let manifest = format!(
            "[pack]\nid = \"test.levels\"\nname = \"Levels\"\nversion = \"1.0.0\"\ngame = \"A8CF4F2A\"\n[[{kind}]]\n{entry}\n"
        );
        std::fs::write(dir.path().join("pack.toml"), manifest).unwrap();
        std::fs::write(dir.path().join("tables.toml"), text).unwrap();
        let pack = ssd_mod::Pack::open(dir.path()).unwrap();
        ssd_mod::build(&vec![0; ssd_mod::ROM_LEN], &[pack], None).unwrap().bytes
    }

    #[test]
    fn without_a_pack_the_levels_end_with_the_table_and_a_unit_row_has_its_one() {
        let game = two_characters().with_image(&vec![0; ssd_mod::ROM_LEN]);
        assert_eq!(Tables::levels(&game, 0), Ok((1, 48)));
        assert_eq!(Tables::levels(&game, 1), Ok((30, 30)));
        assert_eq!(Tables::record(&game, 0, 48, 1).unwrap().level(), 48);
        let over = Tables::record(&game, 0, 49, 1).unwrap_err();
        assert!(over.contains("level 49 is not between 1 and 48"), "{over}");
    }

    #[test]
    fn the_level_rows_of_a_pack_are_the_sets() {
        let text = "[[character]]\nid = 0\ncap = 100\n[character.curve]\nhp = { a = 80, b = 10, c = 1 }\n\
                    ki = { a = 4, b = 0, c = 1 }\nbp = { a = 0, b = 100, c = 1 }\nexp = { a = -10, b = 10, c = 1 }\n";
        let game = two_characters().with_image(&image_of("tables", "file = \"tables.toml\"", text));
        assert_eq!(Tables::levels(&game, 0), Ok((1, 100)));
        let record = Tables::record(&game, 0, 60, 1).unwrap().record;
        assert_eq!((record.level(), record.max_hp(), record.exp()), (60, 80 + 10 * 60, 590));
        assert_eq!(record.bp(), 100 * (1..=60).sum::<u32>());
    }

    #[test]
    fn in_a_chapter_the_curve_of_a_character_capped_below_48_goes_on_from_the_row_of_48() {
        let mut game = two_characters();
        // The row of 48 is a form's, far above the curve.
        let rows = &mut game.catalogue.characters[0].levels;
        (rows[47].bp_gain, rows[47].max_hp, rows[47].ki_gain) = (95_300, 800, 812);
        game.level_cap = Some(999);
        assert_eq!(Tables::floor(&game, 0, 90), Ok(None), "the main story");
        let main = Tables::record(&game, 0, 90, 1).unwrap();
        game.chapter_start = Some(48);
        // At 48 the record is the row itself, with the EXP of the curve.
        let at_48 = Tables::record(&game, 0, 48, 1).unwrap().record;
        assert_eq!((at_48.bp(), at_48.max_hp(), at_48.max_ki()), (100_000, 800, 1_000));
        let own = Anchor { level: 47, bp: 4700, ki: 188, max_hp: 97, exp: 470, byte_0e: 1 };
        assert_eq!(u64::from(at_48.exp()), own.at(48).exp);
        // Above it, the curve from that row, and the EXP of the main story's.
        let at_90 = Tables::record(&game, 0, 90, 1).unwrap();
        let from = Anchor { level: 48, bp: 100_000, ki: 1_000, max_hp: 800, exp: 0, byte_0e: 1 };
        let point = from.at(90);
        let bp = u64::from(at_90.wide.bp_high) << 24 | u64::from(at_90.record.bp());
        assert_eq!((bp, at_90.record.max_hp()), (point.bp, point.max_hp));
        assert_eq!(at_90.record.exp(), main.record.exp());
        let floor = Floor { bp: point.bp, max_hp: point.max_hp, max_ki: point.ki as u16 };
        assert_eq!(Tables::floor(&game, 0, 90), Ok(Some(floor)));
        assert_eq!(Tables::floor(&game, 0, 47), Ok(None), "below the chapter's start");
        assert_eq!(Tables::floor(&game, 1, 90), Ok(None), "no level table");
        game.catalogue.characters[0].level_cap = 48;
        assert_eq!(Tables::floor(&game, 0, 90), Ok(None), "the row of 48 is one of its levels");
        game.level_cap = None;
        game.catalogue.characters[0].level_cap = 47;
        assert_eq!(Tables::floor(&game, 0, 48), Ok(None), "no level cap: the table ends at 48");
    }

    /// The image of a chapter's session whose pack gives its `free_progression` the rules of the levels: level 48 begins at
    /// 400 000 EXP, and character 1 (the second of the tests) has 250 percent of its battle power.
    fn chapter_image() -> Vec<u8> {
        let dir = tempfile::tempdir().unwrap();
        let manifest = "[pack]
id = \"test.curve\"
name = \"Curve\"
version = \"1.0.0\"
game = \"A8CF4F2A\"
            [[chapters]]
file = \"chapters.toml\"
[[feature]]
name = \"free_progression\"
ginyu_arrival = 0
            level_cap = 999
exp_at_48 = 400000
gohan_bp_percent = 250
krillin_bp_percent = 100
            tien_bp_percent = 100
yamcha_bp_percent = 100
chiaotzu_bp_percent = 100
chapters = [\"c\"]
";
        let chapters = "[[chapter]]
id = \"c\"
name = \"x\"
map = 0
leader = [1, 1]
follower = [1, 1]
            party = [{ character = 1 }]
";
        std::fs::write(dir.path().join("pack.toml"), manifest).unwrap();
        std::fs::write(dir.path().join("chapters.toml"), chapters).unwrap();
        let pack = ssd_mod::Pack::open(dir.path()).unwrap();
        ssd_mod::build(&vec![0; ssd_mod::ROM_LEN], &[pack], Some("c")).unwrap().bytes
    }

    /// Characters 0 and 1 with the same table of 48 rows, capped at 47 and at 48.
    fn forms_and_five() -> Game {
        let mut game = two_characters();
        let mut second = game.catalogue.characters[0].clone();
        (second.id, second.level_cap) = (1, 48);
        game.catalogue.characters[1] = second;
        game
    }

    fn whole(grown: &Grown) -> (u64, u64) {
        let bp = u64::from(grown.wide.bp_high) << 24 | u64::from(grown.record.bp());
        let exp = u64::from(grown.wide.exp_high) << 24 | u64::from(grown.record.exp());
        (bp, exp)
    }

    #[test]
    fn a_chapters_level_rules_give_one_exp_curve_and_a_share_of_battle_power_from_48() {
        let game = forms_and_five().with_image(&chapter_image());
        // Rows: 100 BP, 4 KI a level; 48 levels are 4 800 BP.
        let row_48 = Anchor { level: 48, bp: 4_800, ki: 192, max_hp: 98, exp: 480, byte_0e: 1 };
        for level in [48_u16, 60, 100, 999] {
            let exp = curve_exp(400_000, level);
            assert_eq!(game.exp_start(level), Some(exp));
            let (plain, five) = (
                Tables::record(&game, 0, level, 1).unwrap(),
                Tables::record(&game, 1, level, 1).unwrap(),
            );
            assert_eq!(whole(&plain), (row_48.at(level).bp, exp), "level {level}");
            assert_eq!(whole(&five), (row_48.with_bp_percent(250).at(level).bp, exp));
            assert_eq!(plain.record.max_hp(), five.record.max_hp(), "battle power alone");
            assert_eq!(plain.record.max_ki(), five.record.max_ki());
        }
        assert_eq!(game.exp_start(47), None, "below 48 the rows stand");
        let below = Tables::record(&game, 1, 47, 1).unwrap();
        assert_eq!(whole(&below), (4_700, 470));
        // A start from a save raises the battle power to the chapter's curve, and nothing else for the five.
        let floor = Floor { bp: row_48.with_bp_percent(250).at(60).bp, max_hp: 0, max_ki: 0 };
        assert_eq!(Tables::floor(&game, 1, 60), Ok(Some(floor)));
        assert_eq!(Tables::floor(&game, 1, 47), Ok(None));
    }

    #[test]
    fn a_packs_rows_with_a_cap_past_100_go_on_past_their_last_row() {
        let text = "[[character]]
id = 0
cap = 999
[character.curve]
hp = { a = 80, b = 10, c = 1 }
                    ki = { a = 4, b = 0, c = 1 }
bp = { a = 0, b = 100, c = 1 }
exp = { a = -10, b = 10, c = 1 }
";
        let game = two_characters().with_image(&image_of("tables", "file = \"tables.toml\"", text));
        assert_eq!(Tables::levels(&game, 0), Ok((1, 999)));
        let row_100 =
            Anchor { level: 100, bp: 505_000, ki: 400, max_hp: 1_080, exp: 990, byte_0e: 0 };
        for level in [100, 101, 500] {
            let grown = Tables::record(&game, 0, level, 1).unwrap();
            let point = row_100.at(level);
            assert_eq!((grown.level(), grown.record.level()), (level, 99));
            assert_eq!(whole(&grown), (point.bp, point.exp), "level {level}");
            assert_eq!(grown.record.max_hp(), point.max_hp);
        }
        assert!(Tables::record(&game, 0, 1000, 1).is_err());
    }

    #[test]
    fn with_the_level_cap_the_levels_go_on_along_the_curve() {
        let mut game = two_characters();
        game.level_cap = Some(999);
        assert_eq!(Tables::levels(&game, 0), Ok((1, 999)));
        assert_eq!(Tables::levels(&game, 1), Ok((30, 30)), "no level table, no cap");
        // Past the game's cap (47) the values are the curve's, from the cap's: BP 4700 at 47.
        let anchor = Anchor { level: 47, bp: 4700, ki: 188, max_hp: 97, exp: 470, byte_0e: 1 };
        for level in [48, 99, 500] {
            let grown = Tables::record(&game, 0, level, 1).unwrap();
            let point = anchor.at(level);
            assert_eq!(grown.level(), level);
            assert_eq!(u16::from(grown.record.level()), level.min(99));
            let bp = u64::from(grown.wide.bp_high) << 24 | u64::from(grown.record.bp());
            let exp = u64::from(grown.wide.exp_high) << 24 | u64::from(grown.record.exp());
            assert_eq!((bp, exp), (point.bp, point.exp), "level {level}");
            assert_eq!(grown.record.max_hp(), point.max_hp);
            assert_eq!(grown.wide.level, if level > 99 { level } else { 0 });
        }
        assert!(Tables::record(&game, 0, 1000, 1).is_err());
        // The image says the cap: the feature's slot.
        let feature = "name = \"free_progression\"\nginyu_arrival = 0\nlevel_cap = 200";
        let game = two_characters().with_image(&image_of("feature", feature, ""));
        assert_eq!(Tables::levels(&game, 0), Ok((1, 200)));
    }
}
