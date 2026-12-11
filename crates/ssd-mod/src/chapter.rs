//! The chapters of a data pack (M10, Task 8): a chapter is a start the title can offer, with a party and its levels, the place,
//! the story flags, the money and the items the start has. A pack's `[[chapters]]` entry names a file, which holds the
//! `[[chapter]]` tables of this module's form:
//!
//! ```toml
//! [[chapter]]
//! id = "androids"                 # 1 to 32 of a-z, 0-9 and _; unique in the set (the chapter's save folder is named by it)
//! name = "The Androids"           # the name the title shows
//! description = "Goku's family."  # what the chapter is, a few lines; default empty
//! needs_completed = true          # waits for the game to be completed (see `unlocked`); default false
//! needs_chapter = "androids"      # waits for another chapter of the set to be completed; default none
//! map = 64                        # 0 to 47 (an original map) or 64 to 127 (a pack map of the set); never 48 to 63 (towns)
//! leader = [1024, 768]            # the leader's position, in pixels of the map
//! follower = [896, 648]           # the camera's spot: 128 left of and 120 above the leader
//! party = [{ character = 0 }, { character = 1, level = 20 }]   # 1 to 9 members, each character once; level 1 to 100, default 48
//! flags = [3, 29]                 # story flags set at the start, 0 to 127; default none
//! flagx = [1]                     # extended flags set at the start, 0 to 2047; default none
//! wide_bp = true                  # the wide-BP block is live from the start; default false
//! items = [{ object = 5, count = 3 }]   # objects of the item list, each entry given `count` times; 24 entries at most; default none
//! zeni = 200                      # 0 to 999; default 0
//! level_floor = 60                # 1 to 100; default 48 (see `Source`)
//! join_below = 3                  # 0 to 99: a `join` brings the fighter at least that near the party's highest level
//!
//! [[chapter.cast]]                # who a character slot is in this chapter; one table per slot changed; default none
//! slot = 9                        # 0 to 11, each once
//! name = "Trunks"                 # plain text, at most 15 tiles
//! face = 107                      # the face index that portrays the slot, 0 to 255
//! unit = 107                      # the slot's unit id in the chapter, 0 to 127 but 74, each once
//! cap = 100                       # the level cap, 1 to 999 (past the table's 100 rows its law goes on)
//! [chapter.cast.curve]            # the level table: the curve, or 100 `[[chapter.cast.row]]`, as in a `[[character]]`
//! hp = { a = 80, b = 12, c = 1.0 }
//! ki = { a = 4, b = 0, c = 1.0 }
//! bp = { a = 0, b = 100, c = 1.2 }
//! exp = { a = -10, b = 10, c = 2.5 }
//! ```
//!
//! [`synthesize`] builds the save slot a chapter session starts from: slot 1, written the way the game's save routine writes it
//! (the mark, the checksum and the backup, by `ssd_save::SaveFile::set_slot`). The party's records come from [`Tables`], which the
//! game's own tables give (the builder of `save-edit`, in `ssd_catalogue`), so a chapter's records are the ones `save-edit` makes for
//! the same party. The chapter session loads that slot as the game's Continue does, with no title; the extended flags, and what of a level its record cannot hold, go to the
//! `ssd.mods` sidecar of the slot ([`Synthesized::sidecar`], the one writer of that file for a chapter's slot).
//!
//! The levels come from a [`Source`]: a fresh start (each member's own `level`, the chapter's `level_floor` without one), or a
//! slot of a save of the main story or a chapter's save, whose levels, EXP and BP the members keep, from `level_floor` up to
//! the highest level the set gives them. A slot of the cast starts at the highest level of the rest of the party, unless a
//! chapter's save has that cast member: then it keeps its own.
//!
//! From a save the start also has that save's money added to the chapter's, and its items beside the chapter's, the story's
//! own ([`story_item`]) left behind. The units go into the Enhanced bag of the slot ([`Synthesized::bag`]).

use crate::Family;
use crate::tables::{self, CharacterLevels, Compiled, CurveDef, OverrideDef, RowDef};
use serde::Deserialize;
use ssd_menus::bag::{self, Bag, Class, Rules};
use ssd_menus::levels::{Point, RECORD_LEVEL_MAX};
use ssd_menus::mods_state::{HIGH_BYTES, LEVEL_BYTES, ModState, ModsSidecar, SNAPSHOT_HIGH_AT};
use ssd_menus::saveedit::{self, Wide};
use ssd_save::{
    CHECKSUM_OFFSET, Card, FLAG_BYTES, HAND_CARDS, ITEM_SLOTS, Item, PARTY_MAX, Position,
    ROSTER_LEN, Record, SLOT_BASES, SLOT_COUNT, SaveFile, Slot, SlotStatus, ZENI_MAX,
};
use std::fmt;

/// The original maps a chapter may start on: `0` to `47`. `48` to `63` are the town screens, which are not rooms.
pub const ORIGINAL_MAPS: u8 = 48;
/// The last town screen (`48` to `63`).
const LAST_TOWN: u8 = 63;
/// The highest map id a chapter may name (the pack maps are `64` to `127`, see [`crate::map`]).
const LAST_MAP: u8 = 127;
/// The longest chapter id.
const MAX_ID_LEN: usize = 32;
/// The highest level a party member of a chapter starts at (the level cap the plan gives).
pub const MAX_LEVEL: u8 = 100;
/// The level a member starts at without a level of its own, and the lowest one a member of a save of the main story keeps: the
/// original's cap.
pub const START_LEVEL: u16 = 48;
/// The extended flags: 2048 of them, in [`FLAGX_BYTES`] bytes (flag `n` is bit `n % 8` of byte `n / 8`).
pub const FLAGX_COUNT: u16 = 2048;
/// The bytes of the extended flags of a slot's sidecar.
pub const FLAGX_BYTES: usize = FLAGX_COUNT as usize / 8;
/// The page offsets the synthesis writes beyond what [`ssd_save::Slot`] names: the map (`$01A0`) and the countdown byte
/// (`$01E4`, title-chapters.md, section 12).
pub(crate) const MAP_AT: usize = 0xA0;
pub(crate) const COUNTDOWN_AT: usize = 0xE4;

/// The unit of the temporary party record the story builds (`01:EAD5`, the borrowed Vegeta), which earns no EXP.
const TEMPORARY_UNIT: i64 = 0x4A;

/// The highest unit id of a cast slot.
const MAX_CAST_UNIT: i64 = 127;

/// One character slot of a chapter's cast: who the slot is in this chapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastSlot {
    /// The character id, 0 to 11.
    pub slot: u8,
    /// The slot's name, at most 15 tiles.
    pub name: String,
    /// The face index that portrays the slot.
    pub face: u8,
    /// The slot's unit id in the chapter: byte `+01` of its record (its commands and its battle picture).
    pub unit: u8,
    /// The level table of the slot.
    pub levels: CharacterLevels,
    /// The level cap, 1 to 999.
    pub cap: u16,
}

impl CastSlot {
    /// The slots of the image the cast slot fills: the level rows and cap of its character, the cast item of its character
    /// ([`Family::Cast`]) and the face of its unit ([`Family::CastFace`]).
    ///
    /// # Errors
    ///
    /// The text of the refusal of a name that does not encode.
    pub fn compiled(&self) -> Result<Vec<Compiled>, String> {
        let name = tables::name_bytes(&format!("cast slot {}", self.slot), &self.name)
            .map_err(|error| error.to_string())?;
        let id = u16::from(self.slot);
        let mut items: Vec<Compiled> = tables::level_slots(id, &self.levels, self.cap);
        let mut cast = vec![self.unit];
        cast.extend(name);
        items.push(Compiled { family: Family::Cast, id, bytes: cast });
        let unit = u16::from(self.unit);
        items.push(Compiled { family: Family::CastFace, id: unit, bytes: vec![self.face] });
        Ok(items)
    }

    /// The party record of the slot at `level`, as the records of `save-edit` are made (the BP and KI of the rows up to the
    /// level added, the rest from the level's row; past the table's last row the law of the level cap from that row,
    /// `ssd_menus::levels`), for a member who joins as `join_order`. A battle power or an EXP past the record's 24 bits has
    /// its high part in the [`Grown::wide`], and so has the level of a slot whose cap is over 100, whose record's byte stops
    /// at 99.
    ///
    /// # Errors
    ///
    /// A level that is not 1 to the slot's cap.
    pub fn record(&self, level: u16, join_order: u8) -> Result<Grown, String> {
        let refused =
            || format!("cast slot {}: level {level} is not 1 to its cap {}", self.slot, self.cap);
        if !(1..=self.cap).contains(&level) {
            return Err(refused());
        }
        let rows = self.levels.rows();
        let point = if usize::from(level) <= rows.len() {
            let upto = &rows[..usize::from(level)];
            let row = upto[upto.len() - 1];
            Point {
                level,
                bp: upto.iter().map(|row| u64::from(row.bp)).sum(),
                ki: upto.iter().map(|row| u64::from(row.ki)).sum(),
                max_hp: row.hp,
                exp: u64::from(row.exp),
                byte_0e: row.tie,
            }
        } else {
            self.levels.anchor().ok_or_else(refused)?.at(level)
        };
        let ki = u16::try_from(point.ki).unwrap_or(u16::MAX);
        let mut record = Record::blank();
        record.set_flags(0xC0);
        record.set_unit_id(self.unit);
        record.set_character_id(self.slot);
        // The two bytes the game sets that are not decoded, as `ssd_catalogue::game::new_record` sets them.
        record.0[0x17] = 0x1E;
        record.0[0x1B] = join_order;
        // A cap the record's byte holds keeps the level there; a higher one stops the byte at 99, as the game does.
        let most =
            if usize::from(self.cap) > rows.len() { u16::from(RECORD_LEVEL_MAX) } else { self.cap };
        let byte = level.min(most);
        record.set_level(byte as u8);
        record.set_bp((point.bp & 0xFF_FFFF) as u32);
        record.set_hp(point.max_hp);
        record.set_max_hp(point.max_hp);
        record.set_ki(ki);
        record.set_max_ki(ki);
        record.set_byte_0e(point.byte_0e);
        let wide = Wide {
            level: if level > byte { level } else { 0 },
            bp_high: u16::try_from(point.bp >> 24).unwrap_or(u16::MAX),
            ..Wide::default()
        };
        Ok(Grown { record, wide }.with_exp(point.exp))
    }
}

/// One chapter of a `chapters.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chapter {
    /// The id: unique in the set, `[a-z0-9_]`, 1 to 32 characters.
    pub id: String,
    /// The name the title shows.
    pub name: String,
    /// What the chapter is, in a few lines (the loader screen shows it); empty when the file gives none.
    pub description: String,
    /// Whether the chapter waits for the game to be completed (see [`unlocked`]).
    pub needs_completed: bool,
    /// The chapter of the set that must be completed (its `chapter.end`) before this one is offered (see [`unlocked`]).
    pub needs_chapter: Option<String>,
    /// The map the chapter starts on.
    pub map: u8,
    /// The leader's position on the map, in pixels.
    pub leader: Position,
    /// The follower's position on the map, in pixels.
    pub follower: Position,
    /// The party, the leader first.
    pub party: Vec<Member>,
    /// The characters the slot holds a record of although they are not in the party at the start: a scene's `join`
    /// brings them in.
    pub roster: Vec<u8>,
    /// The story flags set at the start (0 to 127).
    pub flags: Vec<u8>,
    /// The extended flags set at the start (0 to 2047).
    pub flagx: Vec<u16>,
    /// The entries of the item list at the start, in order.
    pub items: Vec<ItemCount>,
    /// The money at the start.
    pub zeni: u16,
    /// Whether the chapter's fighters can pass the record's 24 bits of BP (a Super Saiyan's boost): its start then always
    /// has a mod state with the wide-BP block, so that the block is live from the first frame.
    pub wide_bp: bool,
    /// The level a member without its own starts at on a fresh start, and the lowest one a member keeps from a save (as
    /// far as the set's table of the character goes): [`START_LEVEL`] when the file gives none.
    pub level_floor: u16,
    /// With a value `n`, a fighter a scene's `join` brings in comes at least at the highest level of the party's members
    /// minus `n`, never below its own level or [`Chapter::level_floor`]; `None` leaves the record as the roster has it.
    pub join_below: Option<u8>,
    /// The character slots the chapter changes, in the order the file gives them.
    pub cast: Vec<CastSlot>,
}

/// A party member of a chapter: the character (0 to 11) and the level the member starts at on a fresh start (1 to 100);
/// the chapter's [`Chapter::level_floor`] without one, or the nearest level the set gives the character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Member {
    pub character: u8,
    pub level: Option<u8>,
}

/// An object of the item list and the number of entries of it the start gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemCount {
    pub object: u8,
    pub count: u8,
}

/// The game's own tables a chapter's slot is built from, as the set of packs of the chapter's session has them. The party's
/// records are the game's builder's (the code `save-edit` uses, in `ssd_catalogue`); the attribute byte of an object is the game's
/// table. This crate reads no ROM itself.
pub trait Tables {
    /// The lowest and the highest level the set gives `character`: 1 and the end of its level table or the set's cap, or twice
    /// the one level of a character whose stats come from a unit row.
    ///
    /// # Errors
    ///
    /// A text that names the character, when the tables have no such one.
    fn levels(&self, character: u8) -> Result<(u16, u16), String>;

    /// The record of `character` at `level`, for a member who joins the party as `join_order` (1 for the first member).
    ///
    /// # Errors
    ///
    /// A text that names what the tables do not give: no such character, or a level outside its table.
    fn record(&self, character: u8, level: u16, join_order: u8) -> Result<Grown, String>;

    /// What a chapter's start gives `character` at least at `level` (see [`Floor`]), when the set's own record of that level
    /// can be weaker than the chapter's fresh start; `None` otherwise.
    ///
    /// # Errors
    ///
    /// A text that names what the tables do not give.
    fn floor(&self, character: u8, level: u16) -> Result<Option<Floor>, String> {
        let _ = (character, level);
        Ok(None)
    }

    /// The EXP `level` begins at on the one curve the set gives every member of the chapter, `None` when each character
    /// keeps its own table's.
    fn exp_start(&self, level: u16) -> Option<u64> {
        let _ = level;
        None
    }

    /// The attribute byte the game keeps for the object `object` of the item list.
    ///
    /// # Errors
    ///
    /// A text that names the object, when the table has no such one.
    fn item_attribute(&self, object: u8) -> Result<u8, String>;
}

/// The least battle power, maximum HP and maximum KI of a member a chapter starts with. A level cap's curve goes on from a
/// character's last level of the game, which for some is below the chapter's start ([`START_LEVEL`]), where the game's table
/// has the stronger row of a form: without a floor a member of a higher level would be weaker than a fresh start's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Floor {
    pub bp: u64,
    pub max_hp: u16,
    pub max_ki: u16,
}

/// A party member as the slot gets it: the record, and what of its level the record cannot hold (`docs/mods/state.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grown {
    pub record: Record,
    pub wide: Wide,
}

impl Grown {
    /// The member with at least the battle power, HP and KI of `floor`; HP and KI full where it raised them.
    #[must_use]
    pub fn raised_to(mut self, floor: Floor) -> Self {
        let bp = u64::from(self.wide.bp_high) << 24 | u64::from(self.record.bp());
        if floor.bp > bp {
            self.record.set_bp((floor.bp & 0xFF_FFFF) as u32);
            self.wide.bp_high = u16::try_from(floor.bp >> 24).unwrap_or(u16::MAX);
        }
        if floor.max_hp > self.record.max_hp() {
            self.record.set_max_hp(floor.max_hp);
            self.record.set_hp(floor.max_hp);
        }
        if floor.max_ki > self.record.max_ki() {
            self.record.set_max_ki(floor.max_ki);
            self.record.set_ki(floor.max_ki);
        }
        self
    }

    /// The member with `exp` experience, its part past the record's 24 bits in the [`Grown::wide`].
    #[must_use]
    pub fn with_exp(mut self, exp: u64) -> Self {
        self.record.set_exp((exp & 0xFF_FFFF) as u32);
        self.wide.exp_high = u8::try_from(exp >> 24).unwrap_or(u8::MAX);
        self
    }

    /// The member's level: the wide one while the record's byte agrees with it.
    #[must_use]
    pub fn level(&self) -> u16 {
        saveedit::level_of(&self.record, &self.wide)
    }
}

/// Where the levels of a chapter's party come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A new start: each member's `level` of the chapter (its [`Chapter::level_floor`] without one).
    Fresh,
    /// A slot (0 to 2) of a save of the main story: `sram` is its `ssd.sav`, `mods` the `ssd.mods` and `bag` the `ssd.bag`
    /// beside it, when there are. The levels, the EXP, the BP, the money and the items that are not the story's are taken.
    /// The files are only read.
    Save { sram: Vec<u8>, mods: Option<Vec<u8>>, bag: Option<Vec<u8>>, slot: u8 },
    /// The save of a chapter, from its own folder: `sram`, `mods` and `bag` as above. The slot is its most advanced one
    /// ([`latest_slot`]). As above, and the levels of this chapter's cast members that save holds under the same unit too.
    /// Only read.
    Chapter { sram: Vec<u8>, mods: Option<Vec<u8>>, bag: Option<Vec<u8>> },
}

/// The bit of an object's attribute that marks a story object, and the one of an object that cannot be dropped.
const STORY_BIT: u8 = 0x20;
const NO_DROP_BIT: u8 = 0x04;

/// Whether the object `object` of attribute `attribute` is a story's own, which a save does not take into a chapter: a key
/// item of the bag or one the story hands out ([`bag::story_object`]), or one that cannot be dropped.
#[must_use]
pub fn story_item(object: u8, attribute: u8) -> bool {
    bag::story_object(attribute & STORY_BIT != 0, object) || attribute & NO_DROP_BIT != 0
}

/// The slot of a chapter's save its levels are taken from: of the slots with a game, the one whose party has the highest
/// sum of levels, then of EXP; the first of equals. A chapter's start writes slot 1, and the player's own Saves any of the
/// three, so the most advanced one is the story's furthest. `None` when no slot holds a game.
#[must_use]
pub fn latest_slot(sram: &[u8], mods: Option<&[u8]>) -> Option<u8> {
    let mut best: Option<((u32, u64), u8)> = None;
    for index in 0..SLOT_COUNT as u8 {
        let Ok(saved) = Saved::read(sram, mods, index) else { continue };
        let progress = saved.progress();
        if best.is_none_or(|(furthest, _)| progress > furthest) {
            best = Some((progress, index));
        }
    }
    best.map(|(_, slot)| slot)
}

/// The slot of a save the levels are copied from, with its mod state.
struct Saved {
    slot: Slot,
    state: ModState,
    /// A chapter's save, not the main story's.
    chapter: bool,
    /// The slot's number (0 to 2) and checksum word: what the sidecars key it by.
    key: (u8, u16),
}

impl Saved {
    /// The game in slot `slot` of the save `sram`, with its entry of the sidecar `mods`. A sidecar that is not one, or without
    /// an entry for that very save, gives a state with nothing wide, as the game reads it.
    fn read(sram: &[u8], mods: Option<&[u8]>, slot: u8) -> Result<Self, String> {
        let number = usize::from(slot) + 1;
        let none = || format!("slot {number} of the saved game holds no game");
        if usize::from(slot) >= SLOT_COUNT {
            return Err(format!("slot {number} of the saved game: a save has {SLOT_COUNT} slots"));
        }
        let file =
            SaveFile::from_bytes(sram).map_err(|error| format!("the saved game: {error}"))?;
        let index = usize::from(slot);
        if !matches!(file.status(index), Ok(SlotStatus::Good | SlotStatus::FromBackup)) {
            return Err(none());
        }
        let found = file.slot(index).map_err(|_| none())?;
        let at = SLOT_BASES[index] + CHECKSUM_OFFSET;
        let checksum = u16::from_le_bytes([sram[at], sram[at + 1]]);
        let state = mods
            .and_then(|bytes| ModsSidecar::from_bytes(bytes).ok())
            .and_then(|sidecar| sidecar.entry_for(slot, checksum).cloned())
            .unwrap_or_default();
        Ok(Self { slot: found, state, chapter: false, key: (slot, checksum) })
    }

    /// The units of the items the slot holds, each with its state word: those of its bag in the sidecar `bags`, when it
    /// has one for this very save, else the entries of its list.
    fn units(&self, bags: Option<&[u8]>) -> Vec<(u8, u16)> {
        let sidecar = bags.and_then(|bytes| bag::Sidecar::from_bytes(bytes).ok());
        if let Some(kept) =
            sidecar.as_ref().and_then(|sidecar| sidecar.bag_for(self.key.0, self.key.1))
        {
            return kept
                .stacks()
                .iter()
                .flat_map(|stack| {
                    std::iter::repeat_n((stack.object, stack.extra), usize::from(stack.count))
                })
                .collect();
        }
        let words = self.slot.item_words();
        self.slot.items().iter().zip(words).map(|(item, word)| (item.id, word)).collect()
    }

    /// The most advanced game of a chapter's save (see [`latest_slot`]).
    fn of_chapter(sram: &[u8], mods: Option<&[u8]>) -> Result<Self, String> {
        let slot =
            latest_slot(sram, mods).ok_or_else(|| "the chapter's save holds no game".to_owned())?;
        Ok(Self { chapter: true, ..Self::read(sram, mods, slot)? })
    }

    /// How far the game is: the sum of its party's levels, then of its party's EXP.
    fn progress(&self) -> (u32, u64) {
        self.slot.party().iter().fold((0, 0), |(levels, exp), &id| {
            let Ok(record) = self.slot.record(id) else { return (levels, exp) };
            let wide = self.wide_of(id);
            (
                levels + u32::from(saveedit::level_of(&record, &wide)),
                exp + (u64::from(record.exp()) | u64::from(wide.exp_high) << 24),
            )
        })
    }

    /// Character `id` as the save has it, when it joined the story.
    fn member(&self, id: u8) -> Option<Grown> {
        let record = self.slot.record(id).ok().filter(|record| saveedit::joined(record, id))?;
        Some(Grown { record, wide: self.wide_of(id) })
    }

    /// What the mod state adds to the record of character `id`. The BP's high part is kept per party position; a member
    /// who is not in the party has it in its snapshot's part (`docs/mods/state.md`).
    fn wide_of(&self, id: u8) -> Wide {
        let pair = |bytes: &[u8], at: usize| {
            bytes.get(at..at + 2).map_or(0, |part| u16::from_le_bytes([part[0], part[1]]))
        };
        let character = usize::from(id);
        let (level, exp_high) = self.state.levels.as_deref().map_or((0, 0), |levels| {
            let exp = levels.get(2 * ROSTER_LEN + character).copied().unwrap_or(0);
            (pair(levels, 2 * character), exp)
        });
        let position = self.slot.party().iter().position(|&member| member == id);
        let at = position.map_or(SNAPSHOT_HIGH_AT + 2 * character, |position| 2 * position);
        let bp_high = self.state.high.as_deref().map_or(0, |high| pair(high, at));
        Wide { level, exp_high, bp_high }
    }

    /// The cast member `cast` as a chapter's save has it: a record of its slot under its unit. The main story's save has
    /// none (its slot is the original character). A cast's level goes to 100, past what the game's own records hold.
    fn cast_member(&self, cast: &CastSlot) -> Option<Grown> {
        let record = self.slot.record(cast.slot).ok().filter(|record| {
            self.chapter
                && record.character_id() == cast.slot
                && record.unit_id() == cast.unit
                && (1..=MAX_LEVEL).contains(&record.level())
                && record.max_hp() != 0
        })?;
        Some(Grown { record, wide: self.wide_of(cast.slot) })
    }

    /// Character `id` of a chapter who joins as `join_order`: the save's levels from the chapter's `level_floor` (as far
    /// as the character goes) to the highest level of the set. In that range the record is the tables' with the save's
    /// values ([`copied`]); below it, or above it, the tables' record at that end.
    fn grown(
        &self,
        tables: &dyn Tables,
        id: u8,
        join_order: u8,
        level_floor: u16,
    ) -> Result<Grown, String> {
        let (lowest, highest) = tables.levels(id)?;
        let floor = level_floor.clamp(lowest, highest);
        let saved = self.member(id);
        let level = saved.map_or(0, |saved| saved.level());
        let Some(saved) = saved.filter(|_| (floor..=highest).contains(&level)) else {
            return tables.record(id, level.clamp(floor, highest), join_order);
        };
        Ok(copied(tables.record(id, floor, join_order)?.record, saved))
    }
}

/// `record` with the level, EXP, BP, maximum HP and KI and byte `$0E` of `saved` (HP and KI full), and its wide parts.
fn copied(mut record: Record, saved: Grown) -> Grown {
    let from = saved.record;
    record.set_level(from.level());
    record.set_bp(from.bp());
    record.set_exp(from.exp());
    record.set_max_hp(from.max_hp());
    record.set_hp(from.max_hp());
    record.set_max_ki(from.max_ki());
    record.set_ki(from.max_ki());
    record.set_byte_0e(from.byte_0e());
    Grown { record, wide: saved.wide }
}

/// The slot a chapter starts from, and what its sidecar keeps beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Synthesized {
    /// The save, with the chapter's slot as slot 1 (index 0): the mark, the checksum and the backup are written.
    pub save: SaveFile,
    /// The extended flags of the chapter ([`FLAGX_BYTES`] bytes, flag `n` at bit `n % 8` of byte `n / 8`), for the `ssd.mods`
    /// sidecar of that slot; `None` when the chapter sets none.
    pub flagx: Option<Vec<u8>>,
    /// The BP's high parts ([`HIGH_BYTES`] bytes, by party position), when a member's BP is past the record's 24 bits.
    pub high: Option<Vec<u8>>,
    /// The wide levels ([`LEVEL_BYTES`] bytes), when a member's level or EXP is past what the record holds.
    pub levels: Option<Vec<u8>>,
    /// The Enhanced bag of a start from a save, which holds more units than the item list shows.
    pub bag: Option<Bag>,
}

impl Synthesized {
    /// The bytes of the `ssd.bag` sidecar of the slot, keyed by the slot's checksum; `None` for a start without a bag of
    /// its own (a new start: the game makes the bag from the item list).
    #[must_use]
    pub fn bag_sidecar(&self) -> Option<Vec<u8>> {
        let kept = self.bag.as_ref()?;
        let mut sidecar = bag::Sidecar::empty();
        sidecar.store(0, self.checksum(), kept);
        Some(sidecar.to_bytes())
    }

    fn checksum(&self) -> u16 {
        let bytes = self.save.as_bytes();
        let at = SLOT_BASES[0] + CHECKSUM_OFFSET;
        u16::from_le_bytes([bytes[at], bytes[at + 1]])
    }

    /// The bytes of the `ssd.mods` sidecar of the slot, keyed by the slot's checksum; `None` when it keeps nothing.
    #[must_use]
    pub fn sidecar(&self) -> Option<Vec<u8>> {
        let state = ModState {
            flags: self.flagx.clone(),
            high: self.high.clone(),
            levels: self.levels.clone(),
            door: None,
            party: None,
        };
        if state.is_empty() {
            return None;
        }
        let mut sidecar = ModsSidecar::empty();
        sidecar.store(0, self.checksum(), state);
        Some(sidecar.to_bytes())
    }
}

/// Why a chapters file, or a chapter of a set, is refused. Each names the chapter by its number in the file or by its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChapterError {
    /// The file is not a chapters file: its TOML does not parse, or it has a key other than `chapter`.
    File(String),
    /// Chapter `index` (counted from 1) is refused for `problem`.
    Entry { index: usize, problem: String },
    /// The id `id` is given by two chapters of the set, in the packs `first` and `second`.
    Duplicate { id: String, first: String, second: String },
    /// Chapter `id` starts on `map`, which is neither an original map nor a pack map of the set.
    MissingMap { id: String, map: u8 },
    /// Chapter `id` cannot be built: `problem` is the tables' text or the slot's refusal.
    Synthesis { id: String, problem: String },
    /// The cast of chapter `id` needs data the set does not give the chapter: a new unit or face without its entry.
    Cast { id: String, problem: String },
    /// Chapter `id` waits for the chapter `needs`, which no pack of the set offers: it could never be opened.
    MissingChapter { id: String, needs: String },
}

impl fmt::Display for ChapterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(message) => write!(f, "the file is not a chapters file: {message}"),
            Self::Entry { index, problem } => write!(f, "chapter {index}: {problem}"),
            Self::Duplicate { id, first, second } => write!(
                f,
                "the chapter `{id}` is given by the packs `{first}` and `{second}`: the ids of a set are unique"
            ),
            Self::MissingMap { id, map } => write!(
                f,
                "chapter `{id}`: map {map} is neither an original map (0 to 47) nor a pack map of the set"
            ),
            Self::MissingChapter { id, needs } => write!(
                f,
                "chapter `{id}`: needs_chapter names `{needs}`, which no pack of the set offers"
            ),
            Self::Synthesis { id, problem } | Self::Cast { id, problem } => {
                write!(f, "chapter `{id}`: {problem}")
            }
        }
    }
}

impl std::error::Error for ChapterError {}

/// A `[[chapter]]` table as it is written. Every key is known; each number is checked by [`parse`] afterwards, so the
/// range is named in the error.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawChapter {
    id: String,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    needs_completed: bool,
    #[serde(default)]
    needs_chapter: Option<String>,
    map: i64,
    leader: Vec<i64>,
    follower: Vec<i64>,
    party: Vec<RawMember>,
    #[serde(default)]
    roster: Vec<i64>,
    #[serde(default)]
    flags: Vec<i64>,
    #[serde(default)]
    flagx: Vec<i64>,
    #[serde(default)]
    items: Vec<RawItem>,
    #[serde(default)]
    zeni: i64,
    #[serde(default)]
    wide_bp: bool,
    #[serde(default)]
    level_floor: Option<i64>,
    #[serde(default)]
    join_below: Option<i64>,
    #[serde(default)]
    cast: Vec<RawCast>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCast {
    slot: i64,
    name: String,
    face: i64,
    unit: i64,
    cap: i64,
    #[serde(default)]
    row: Vec<RowDef>,
    #[serde(default)]
    curve: Option<CurveDef>,
    #[serde(default)]
    row_override: Vec<OverrideDef>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMember {
    character: i64,
    #[serde(default)]
    level: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawItem {
    object: i64,
    count: i64,
}

/// The chapters of a chapters file, in the order the file gives them.
///
/// # Errors
///
/// [`ChapterError::File`] if the text is not TOML or holds a key other than `chapter`, and [`ChapterError::Entry`] for the
/// first chapter that is refused: a number out of its range, an id that is not valid or given twice in the file, a town map,
/// a party that is empty or too large or repeats a character, and so on.
pub fn parse(text: &str) -> Result<Vec<Chapter>, ChapterError> {
    let table: toml::Table =
        toml::from_str(text).map_err(|error| ChapterError::File(error.to_string()))?;
    if let Some(key) = table.keys().find(|key| key.as_str() != "chapter") {
        return Err(ChapterError::File(format!(
            "the key `{key}` is not `chapter`: a chapters file holds `[[chapter]]` tables"
        )));
    }
    let Some(value) = table.get("chapter") else { return Ok(Vec::new()) };
    let toml::Value::Array(items) = value else {
        return Err(ChapterError::File("`chapter` is not a list of `[[chapter]]` tables".into()));
    };
    let chapters = items
        .iter()
        .enumerate()
        .map(|(at, item)| parse_chapter(at + 1, item))
        .collect::<Result<Vec<_>, _>>()?;
    for (at, chapter) in chapters.iter().enumerate() {
        if chapters[..at].iter().any(|earlier| earlier.id == chapter.id) {
            return Err(ChapterError::Entry {
                index: at + 1,
                problem: format!("the id `{}` is given twice in this file", chapter.id),
            });
        }
    }
    Ok(chapters)
}

/// Chapter `index` (counted from 1), from its table.
fn parse_chapter(index: usize, value: &toml::Value) -> Result<Chapter, ChapterError> {
    let refused = |problem: String| ChapterError::Entry { index, problem };
    let raw: RawChapter =
        value.clone().try_into().map_err(|error: toml::de::Error| refused(error.to_string()))?;
    if !valid_id(&raw.id) {
        return Err(refused(format!(
            "the id `{}` is not 1 to {MAX_ID_LEN} of a-z, 0-9 and _",
            raw.id
        )));
    }
    let name_of_chapter = raw.id.clone();
    let fail = |problem: String| ChapterError::Entry {
        index,
        problem: format!("chapter `{name_of_chapter}`: {problem}"),
    };
    if raw.name.trim().is_empty() {
        return Err(fail("the name is empty".into()));
    }
    if (i64::from(ORIGINAL_MAPS)..=i64::from(LAST_TOWN)).contains(&raw.map) {
        return Err(fail(format!(
            "map {} is a town screen: a chapter starts on an original map (0 to 47) or a pack map (64 to {LAST_MAP})",
            raw.map
        )));
    }
    let map = bounded("map", raw.map, 0, i64::from(LAST_MAP)).map_err(fail)? as u8;
    let leader = position("leader", &raw.leader).map_err(fail)?;
    let follower = position("follower", &raw.follower).map_err(fail)?;
    check_camera(leader, follower).map_err(fail)?;
    let mut party: Vec<Member> = Vec::with_capacity(raw.party.len());
    if raw.party.is_empty() || raw.party.len() > PARTY_MAX {
        return Err(fail(format!(
            "the party has {} members: it takes 1 to {PARTY_MAX}",
            raw.party.len()
        )));
    }
    for member in &raw.party {
        let character =
            bounded("character", member.character, 0, ROSTER_LEN as i64 - 1).map_err(fail)? as u8;
        let level = member
            .level
            .map(|level| bounded("level", level, 1, i64::from(MAX_LEVEL)).map(|level| level as u8))
            .transpose()
            .map_err(fail)?;
        if party.iter().any(|earlier| earlier.character == character) {
            return Err(fail(format!("character {character} is in the party twice")));
        }
        party.push(Member { character, level });
    }
    let mut roster: Vec<u8> = Vec::with_capacity(raw.roster.len());
    for &id in &raw.roster {
        let character =
            bounded("roster character", id, 0, ROSTER_LEN as i64 - 1).map_err(fail)? as u8;
        if party.iter().any(|member| member.character == character) {
            return Err(fail(format!("character {character} is in the party and in the roster")));
        }
        if roster.contains(&character) {
            return Err(fail(format!("character {character} is in the roster twice")));
        }
        roster.push(character);
    }
    let flags = raw
        .flags
        .iter()
        .map(|&flag| bounded("flag", flag, 0, FLAG_BYTES as i64 * 8 - 1).map(|flag| flag as u8))
        .collect::<Result<Vec<_>, _>>()
        .map_err(fail)?;
    let flagx = raw
        .flagx
        .iter()
        .map(|&flag| {
            bounded("extended flag", flag, 0, i64::from(FLAGX_COUNT) - 1).map(|flag| flag as u16)
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(fail)?;
    let mut items = Vec::with_capacity(raw.items.len());
    for item in &raw.items {
        let object = bounded("object", item.object, 0, 255).map_err(fail)? as u8;
        let count = bounded("count", item.count, 1, ITEM_SLOTS as i64).map_err(fail)? as u8;
        items.push(ItemCount { object, count });
    }
    let entries: usize = items.iter().map(|item| usize::from(item.count)).sum();
    if entries > ITEM_SLOTS {
        return Err(fail(format!("the items are {entries} entries: the list holds {ITEM_SLOTS}")));
    }
    let zeni = bounded("zeni", raw.zeni, 0, i64::from(ZENI_MAX)).map_err(fail)? as u16;
    let level_floor = raw
        .level_floor
        .map(|floor| bounded("level_floor", floor, 1, i64::from(MAX_LEVEL)))
        .transpose()
        .map_err(fail)?
        .map_or(START_LEVEL, |floor| floor as u16);
    let join_below = raw
        .join_below
        .map(|below| bounded("join_below", below, 0, 99).map(|below| below as u8))
        .transpose()
        .map_err(fail)?;
    if let Some(needed) = &raw.needs_chapter
        && (!valid_id(needed) || *needed == raw.id)
    {
        return Err(fail(format!("needs_chapter `{needed}` is not the id of another chapter")));
    }
    let cast = parse_cast(&raw.cast).map_err(fail)?;
    for member in &party {
        if let Some(slot) = cast.iter().find(|slot| slot.slot == member.character)
            && let Some(level) = member.level
            && u16::from(level) > slot.cap
        {
            return Err(fail(format!(
                "character {}: level {level} is over the cap {} of its cast slot",
                member.character, slot.cap
            )));
        }
    }
    Ok(Chapter {
        id: raw.id,
        name: raw.name,
        description: raw.description,
        needs_completed: raw.needs_completed,
        needs_chapter: raw.needs_chapter,
        map,
        leader,
        follower,
        party,
        roster,
        flags,
        flagx,
        items,
        zeni,
        wide_bp: raw.wide_bp,
        level_floor,
        join_below,
        cast,
    })
}

/// Whether the screen at the camera's spot (`follower`) is drawn whole when the chapter's map loads. The game builds the
/// map's first 35 columns from 136 left of and 128 above the leader (`06:F14D`), then shows the 256 x 224 screen from the
/// follower, both on the 8 pixel grid: a follower elsewhere shows columns that were never built.
fn check_camera(leader: Position, follower: Position) -> Result<(), String> {
    let fits = |leader: u16, follower: u16, back: u16, slack: u16| {
        let built = leader.saturating_sub(back) & !7;
        (follower & !7).checked_sub(built).is_some_and(|past| past <= slack)
    };
    if fits(leader.x, follower.x, 136, 24) && fits(leader.y, follower.y, 128, 32) {
        return Ok(());
    }
    Err(format!(
        "the follower ({}, {}) does not fit the leader ({}, {}): the screen is drawn from it, so it is 128 left of and 120          above the leader",
        follower.x, follower.y, leader.x, leader.y
    ))
}

/// The cast of a chapter: each slot checked, a slot once and a unit once (its face is looked up by the unit).
fn parse_cast(raw: &[RawCast]) -> Result<Vec<CastSlot>, String> {
    let mut cast: Vec<CastSlot> = Vec::with_capacity(raw.len());
    for one in raw {
        let slot = bounded("cast slot", one.slot, 0, ROSTER_LEN as i64 - 1)? as u8;
        let what = format!("cast slot {slot}");
        if cast.iter().any(|earlier| earlier.slot == slot) {
            return Err(format!("{what} is given twice"));
        }
        let face = bounded(&format!("{what}: face"), one.face, 0, 255)? as u8;
        // The battle's portrait (`1D:85D1`) keeps 7 bits of a fighter's unit id: a higher one would show another face.
        let unit = bounded(&format!("{what}: unit"), one.unit, 0, MAX_CAST_UNIT)?;
        if unit == TEMPORARY_UNIT {
            return Err(format!(
                "{what}: unit {TEMPORARY_UNIT} is the temporary record of the story, which earns no EXP"
            ));
        }
        let unit = unit as u8;
        if cast.iter().any(|earlier| earlier.unit == unit) {
            return Err(format!("{what}: unit {unit} is in the cast twice"));
        }
        let most = i64::from(ssd_menus::levels::LEVEL_MAX);
        let cap = bounded(&format!("{what}: cap"), one.cap, 1, most)? as u16;
        tables::name_bytes(&what, &one.name).map_err(|error| error.to_string())?;
        let levels = tables::character_levels(
            &what,
            "chapter.cast",
            one.curve.as_ref(),
            &one.row,
            &one.row_override,
        )
        .map_err(|error| error.to_string())?;
        cast.push(CastSlot { slot, name: one.name.clone(), face, unit, levels, cap });
    }
    Ok(cast)
}

/// Whether `id` is a chapter id: 1 to 32 characters, each a lowercase letter, a digit or `_`.
#[must_use]
pub fn valid_id(id: &str) -> bool {
    (1..=MAX_ID_LEN).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// `value` when it is from `low` to `high`, else a text that names `what` and the range.
fn bounded(what: &str, value: i64, low: i64, high: i64) -> Result<i64, String> {
    if (low..=high).contains(&value) {
        Ok(value)
    } else {
        Err(format!("{what} is {value}, it must be {low} to {high}"))
    }
}

/// A position: exactly two numbers, each from 0 to 65535.
fn position(what: &str, values: &[i64]) -> Result<Position, String> {
    match values {
        &[x, y] => Ok(Position {
            x: bounded(what, x, 0, 65535)? as u16,
            y: bounded(what, y, 0, 65535)? as u16,
        }),
        _ => Err(format!("{what} takes x and y, two numbers from 0 to 65535")),
    }
}

/// The refusals of the chapters of a set: an id that two chapters of the set give, and a map that is neither an original map
/// nor a pack map of the chapter's own session. `chapters` are the chapters with the id of their pack and the file they are
/// in, `maps` the ids of the set's `[[map]]` entries with their scopes. Each refusal names the pack and the file of the
/// chapter it is about.
#[must_use]
pub fn set_refusals(
    chapters: &[(String, String, Chapter)],
    maps: &[(u8, &[String])],
) -> Vec<(String, String, ChapterError)> {
    let mut refusals = Vec::new();
    for (at, (pack, file, chapter)) in chapters.iter().enumerate() {
        if let Some((first, _, _)) =
            chapters[..at].iter().find(|(_, _, earlier)| earlier.id == chapter.id)
        {
            refusals.push((
                pack.clone(),
                file.clone(),
                ChapterError::Duplicate {
                    id: chapter.id.clone(),
                    first: first.clone(),
                    second: pack.clone(),
                },
            ));
        }
        let in_session = |&(id, scope): &(u8, &[String])| {
            id == chapter.map && crate::applies(scope, Some(&chapter.id))
        };
        if chapter.map >= ORIGINAL_MAPS && !maps.iter().any(in_session) {
            refusals.push((
                pack.clone(),
                file.clone(),
                ChapterError::MissingMap { id: chapter.id.clone(), map: chapter.map },
            ));
        }
        if let Some(needs) = &chapter.needs_chapter
            && chapters.iter().all(|(_, _, other)| other.id != *needs)
        {
            refusals.push((
                pack.clone(),
                file.clone(),
                ChapterError::MissingChapter { id: chapter.id.clone(), needs: needs.clone() },
            ));
        }
    }
    refusals
}

/// Whether a chapter is offered: a cheat unlocks it (`cheat`, the Cheats screen's row), or each thing it waits for is
/// done: the game's completion (`needs_completed`; `completed`: the `completed` file of the saves exists) and the
/// completion of the chapter it names (`needs_chapter`; `chapter_done` tells whether that chapter's own `completed` file
/// exists).
#[must_use]
pub fn unlocked(
    chapter: &Chapter,
    completed: bool,
    chapter_done: impl Fn(&str) -> bool,
    cheat: bool,
) -> bool {
    cheat
        || ((!chapter.needs_completed || completed)
            && chapter.needs_chapter.as_deref().is_none_or(chapter_done))
}

/// The byte at `$01E4` the set-up of a map gives (title-chapters.md, section 6, item 4): a countdown for a few original maps,
/// and 0 for every other map and for a pack map. The values are the research's, not re-read in this batch.
pub(crate) fn countdown(map: u8) -> u8 {
    match map {
        0 | 5 | 11 => 0x0A,
        9 => 0x09,
        16 | 22 => 0x0C,
        24 => 0x0F,
        _ => 0,
    }
}

/// The records of the party of `chapter`, in the party's order, then those of its roster, with the levels of `saved` (`None`: a
/// fresh start). The slots of the cast come last: they take the highest level of the party's others.
fn party_records(
    tables: &dyn Tables,
    chapter: &Chapter,
    saved: Option<&Saved>,
) -> Result<Vec<Grown>, String> {
    let join_order = |index: usize| u8::try_from(index + 1).unwrap_or(u8::MAX);
    let cast_of = |member: &Member| chapter.cast.iter().find(|slot| slot.slot == member.character);
    let roster = chapter.roster.iter().map(|&character| Member { character, level: None });
    let members: Vec<Member> = chapter.party.iter().copied().chain(roster).collect();
    let mut others = Vec::with_capacity(members.len());
    for (index, member) in members.iter().enumerate() {
        if cast_of(member).is_some() {
            others.push(None);
            continue;
        }
        let id = member.character;
        let grown = match saved {
            Some(saved) => saved.grown(tables, id, join_order(index), chapter.level_floor)?,
            None => {
                let level = match member.level {
                    Some(level) => u16::from(level),
                    None => {
                        let (lowest, highest) = tables.levels(id)?;
                        chapter.level_floor.clamp(lowest, highest)
                    }
                };
                tables.record(id, level, join_order(index))?
            }
        };
        others.push(Some(match tables.floor(id, grown.level())? {
            Some(floor) => grown.raised_to(floor),
            None => grown,
        }));
    }
    let highest = others.iter().take(chapter.party.len()).flatten().map(Grown::level).max();
    members
        .iter()
        .zip(others)
        .enumerate()
        .map(|(index, (member, grown))| match (grown, cast_of(member)) {
            (Some(grown), _) => Ok(grown),
            (None, Some(slot)) => {
                if let Some(kept) = saved.and_then(|saved| saved.cast_member(slot)) {
                    return carried(tables, slot, kept, chapter.level_floor, join_order(index));
                }
                // A party of the cast alone has no other level to take.
                let own = match saved {
                    Some(_) => None,
                    None => member.level.map(u16::from),
                };
                let level = highest.or(own).unwrap_or(chapter.level_floor).min(slot.cap);
                cast_record(tables, slot, level, join_order(index))
            }
            (None, None) => Err(format!("character {} has no record", member.character)),
        })
        .collect()
}

/// The record of the cast slot `cast` at `level`: the cast's own (the game's tables know the slot as the original
/// character), on the set's EXP curve when it has one.
fn cast_record(
    tables: &dyn Tables,
    cast: &CastSlot,
    level: u16,
    join_order: u8,
) -> Result<Grown, String> {
    let grown = cast.record(level, join_order)?;
    Ok(match tables.exp_start(level) {
        Some(exp) => grown.with_exp(exp),
        None => grown,
    })
}

/// The cast member `cast` with the levels a chapter's save has for it (`kept`): from `level_floor` to its cap the save's
/// values on the cast's record; below or above, the cast's record at that end.
fn carried(
    tables: &dyn Tables,
    cast: &CastSlot,
    kept: Grown,
    level_floor: u16,
    join_order: u8,
) -> Result<Grown, String> {
    let cap = cast.cap;
    let floor = level_floor.min(cap);
    let level = kept.level();
    let base = cast_record(tables, cast, level.clamp(floor, cap), join_order)?;
    Ok(if (floor..=cap).contains(&level) { copied(base.record, kept) } else { base })
}

/// The symbol of a card that opens a fighter's list of moves (`docs/re/data/cards.md`).
const HITSU: u8 = 5;
/// Where the first card of the hand is drawn, and how far apart the five are, as the game's own hand has them.
const CARD_AT: (u16, u16) = (0x05D4, 8);

/// The hand a chapter starts with. The game deals a hand once, at the start of a new game, and keeps it in the save:
/// an empty one would be five cards of no value. Two of the five are Hitsu, so that the moves are at hand from the
/// first battle.
fn starting_hand() -> [Card; HAND_CARDS] {
    let cards = [([5, 5], 1), ([4, 2], HITSU), ([6, 4], 2), ([7, 6], HITSU), ([3, 7], 3)];
    std::array::from_fn(|k| Card {
        position: CARD_AT.0 + CARD_AT.1 * k as u16,
        values: cards[k].0,
        symbol: cards[k].1,
        flag: 0,
    })
}

/// The slot a chapter starts from (see [`Synthesized`]): the party's records from `tables` (the game's builder) with the levels of
/// `source`, the party list and its size, the map and the positions, the story flags, the money, the items and the countdown byte.
///
/// # Errors
///
/// [`ChapterError::Synthesis`], naming the chapter: a slot of the source without a game, a record or an attribute the tables do
/// not give, or a value the slot refuses.
pub fn synthesize(
    tables: &dyn Tables,
    chapter: &Chapter,
    source: &Source,
) -> Result<Synthesized, ChapterError> {
    let fail = |problem: String| ChapterError::Synthesis { id: chapter.id.clone(), problem };
    let (saved, bags) = match source {
        Source::Fresh => (None, None),
        Source::Save { sram, mods, bag, slot } => {
            (Some(Saved::read(sram, mods.as_deref(), *slot).map_err(fail)?), bag.as_deref())
        }
        Source::Chapter { sram, mods, bag } => {
            (Some(Saved::of_chapter(sram, mods.as_deref()).map_err(fail)?), bag.as_deref())
        }
    };
    let mut party = party_records(tables, chapter, saved.as_ref()).map_err(fail)?;
    let roster = party.split_off(chapter.party.len());
    let mut slot = Slot::empty();
    let mut ids = Vec::with_capacity(chapter.party.len());
    for (member, grown) in chapter.party.iter().zip(&party) {
        slot.set_record(member.character, &grown.record)
            .map_err(|error| fail(error.to_string()))?;
        ids.push(member.character);
    }
    slot.set_party(&ids).map_err(|error| fail(error.to_string()))?;
    for (&character, grown) in chapter.roster.iter().zip(&roster) {
        let mut record = grown.record;
        // Not in use: the scene's `join` marks it, and takes the high part of its BP from the snapshot's (`wide_parts`).
        record.set_flags(0);
        slot.set_record(character, &record).map_err(|error| fail(error.to_string()))?;
    }
    slot.set_page_byte(MAP_AT, chapter.map);
    slot.set_position(chapter.leader, chapter.follower);
    slot.set_hand(&starting_hand());
    for &flag in &chapter.flags {
        slot.set_flag(usize::from(flag), true).map_err(|error| fail(error.to_string()))?;
    }
    let saved_zeni = saved.as_ref().map_or(0, |saved| saved.slot.zeni());
    slot.set_zeni(chapter.zeni.saturating_add(saved_zeni).min(ZENI_MAX))
        .map_err(|error| fail(error.to_string()))?;
    let mut items = Vec::new();
    for entry in &chapter.items {
        let attr = tables.item_attribute(entry.object).map_err(fail)?;
        items
            .extend(std::iter::repeat_n(Item { id: entry.object, attr }, usize::from(entry.count)));
    }
    let bag = match &saved {
        None => {
            slot.set_items(&items).map_err(|error| fail(error.to_string()))?;
            None
        }
        Some(saved) => {
            let (bag, list) = carried_bag(tables, &items, &saved.units(bags));
            slot.set_item_list(&list).map_err(|error| fail(error.to_string()))?;
            Some(bag)
        }
    };
    slot.set_page_byte(COUNTDOWN_AT, countdown(chapter.map));
    let mut save = SaveFile::blank();
    save.set_slot(0, &slot).map_err(|error| fail(error.to_string()))?;
    let flagx = (!chapter.flagx.is_empty()).then(|| {
        let mut bytes = vec![0_u8; FLAGX_BYTES];
        for &flag in &chapter.flagx {
            bytes[usize::from(flag) / 8] |= 1 << (flag % 8);
        }
        bytes
    });
    let kept = chapter.roster.iter().copied().zip(roster);
    let (mut high, levels) = wide_parts(&ids, &party, &kept.collect::<Vec<_>>());
    if chapter.wide_bp && high.is_none() {
        high = Some(vec![0_u8; HIGH_BYTES]);
    }
    Ok(Synthesized { save, flagx, high, levels, bag })
}

/// The bag of a start from a save, and the item list that shows it: the chapter's own items first, so that they always
/// have room, then the units of `saved` as far as the bag's slots and stacks take them. A story's own object
/// ([`story_item`]) and one the set's tables do not know are left behind.
fn carried_bag(
    tables: &dyn Tables,
    chapter: &[Item],
    saved: &[(u8, u16)],
) -> (Bag, Vec<(Item, u16)>) {
    let mut bag = Bag::new(Rules::default());
    let own = chapter.iter().map(|item| (item.id, 0, item.attr));
    let taken = saved.iter().filter_map(|&(object, extra)| {
        let attr = tables.item_attribute(object).ok()?;
        (!story_item(object, attr)).then_some((object, extra, attr))
    });
    for (object, extra, attr) in own.chain(taken) {
        // A full bag takes no more.
        let _ = bag.add(object, extra, Class::of(object, attr & STORY_BIT != 0));
    }
    let list = bag
        .project(None)
        .iter()
        .filter_map(|&id| bag.stack(id))
        .filter_map(|stack| {
            let attr = tables.item_attribute(stack.object).ok()?;
            Some((Item { id: stack.object, attr }, stack.extra))
        })
        .collect();
    (bag, list)
}

/// The sidecar's parts for what the records of `party` (the characters `ids`) cannot hold: the BP's high parts by party
/// position (a `roster` member's by its character, in the snapshot's), and the wide levels with the EXP's high bytes by
/// character (the `roster`'s too). Each is `None` when nobody needs it.
fn wide_parts(
    ids: &[u8],
    party: &[Grown],
    roster: &[(u8, Grown)],
) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let others = roster.iter().map(|(_, grown)| grown);
    let wide_bp = party.iter().chain(others).any(|grown| grown.wide.bp_high != 0);
    let high = wide_bp.then(|| {
        let mut bytes = vec![0_u8; HIGH_BYTES];
        let positions = party.iter().enumerate().map(|(position, grown)| (2 * position, grown));
        let snapshots =
            roster.iter().map(|(id, grown)| (SNAPSHOT_HIGH_AT + 2 * usize::from(*id), grown));
        for (at, grown) in positions.chain(snapshots) {
            bytes[at..at + 2].copy_from_slice(&grown.wide.bp_high.to_le_bytes());
        }
        bytes
    });
    let wide = |grown: &Grown| grown.wide.level != 0 || grown.wide.exp_high != 0;
    let records = || ids.iter().copied().zip(party.iter().copied()).chain(roster.iter().copied());
    let levels = records().any(|(_, grown)| wide(&grown)).then(|| {
        let mut bytes = vec![0_u8; LEVEL_BYTES];
        for (id, grown) in records() {
            let character = usize::from(id);
            bytes[2 * character..2 * character + 2].copy_from_slice(&grown.level().to_le_bytes());
            bytes[2 * ROSTER_LEN + character] = grown.wide.exp_high;
        }
        bytes
    });
    (high, levels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssd_menus::levels::Anchor;
    use ssd_save::{MARK, MARK_OFFSET};

    /// The example of the module documentation, with a second chapter that has the optional keys left out.
    const EXAMPLE: &str = r#"
[[chapter]]
id = "androids"
name = "The Androids"
needs_completed = true
map = 64
leader = [1024, 768]
follower = [896, 648]
party = [{ character = 0, level = 30 }, { character = 1, level = 20 }]
flags = [3, 29]
flagx = [1]
items = [{ object = 5, count = 3 }]
zeni = 200

[[chapter]]
id = "plain_start"
name = "Plain"
map = 0
leader = [1024, 768]
follower = [896, 648]
party = [{ character = 2, level = 1 }]
"#;

    /// Records and attribute bytes of the tests: a record at a level carries the character and the level, the attribute is the
    /// object plus `$40`, and a character or an object the table lacks is an error (the game's tables are not in the tests).
    struct FakeTables {
        /// The highest level of every character.
        cap: u16,
    }

    impl Default for FakeTables {
        fn default() -> Self {
            Self { cap: 48 }
        }
    }

    impl Tables for FakeTables {
        fn levels(&self, character: u8) -> Result<(u16, u16), String> {
            if character > 2 {
                return Err(format!("character {character} is not in the table"));
            }
            Ok((1, self.cap))
        }

        fn record(&self, character: u8, level: u16, join_order: u8) -> Result<Grown, String> {
            if character > 2 || level > self.cap {
                return Err(format!("character {character} at level {level} is not in the table"));
            }
            let mut record = Record::blank();
            record.set_flags(0xC0);
            record.set_character_id(character);
            record.set_level(u8::try_from(level.min(99)).unwrap());
            record.set_hp(level * 10);
            record.set_max_hp(level * 10);
            record.set_byte_0e(join_order);
            Ok(Grown { record, wide: Wide::default() })
        }

        fn item_attribute(&self, object: u8) -> Result<u8, String> {
            if object == 0xFF {
                return Err("object 255 is not in the attribute table".into());
            }
            Ok(object.wrapping_add(0x40))
        }
    }

    fn checksum_of(sram: &[u8], slot: usize) -> u16 {
        let at = SLOT_BASES[slot] + CHECKSUM_OFFSET;
        u16::from_le_bytes([sram[at], sram[at + 1]])
    }

    fn refusal(text: &str) -> String {
        match parse(text) {
            Err(error) => error.to_string(),
            Ok(chapters) => panic!("accepted {chapters:?}"),
        }
    }

    /// One `[[chapter]]` table: the id, the name, the map, the leader, the party, and `extra` lines.
    fn table(id: &str, name: &str, map: &str, leader: &str, party: &str, extra: &str) -> String {
        format!(
            "[[chapter]]\nid = \"{id}\"\nname = \"{name}\"\nmap = {map}\nleader = {leader}\nfollower = [1, 2]\nparty = {party}\n{extra}\n"
        )
    }

    #[test]
    fn the_example_parses_with_its_values_and_its_defaults() {
        let chapters = parse(EXAMPLE).unwrap();
        assert_eq!(chapters.len(), 2);
        let androids = &chapters[0];
        assert_eq!(androids.id, "androids");
        assert!(androids.needs_completed);
        assert_eq!(androids.map, 64);
        assert_eq!(androids.leader, Position { x: 1024, y: 768 });
        assert_eq!(androids.follower, Position { x: 896, y: 648 });
        assert_eq!(
            androids.party,
            [Member { character: 0, level: Some(30) }, Member { character: 1, level: Some(20) }]
        );
        assert_eq!(androids.flags, [3, 29]);
        assert_eq!(androids.flagx, [1]);
        assert_eq!(androids.items, [ItemCount { object: 5, count: 3 }]);
        assert_eq!(androids.zeni, 200);
        let plain = &chapters[1];
        assert!(!plain.needs_completed, "the default is false");
        assert!(plain.flags.is_empty() && plain.flagx.is_empty() && plain.items.is_empty());
        assert_eq!(plain.zeni, 0);
        assert!(parse("").unwrap().is_empty(), "a file with no chapter holds none");
    }

    #[test]
    fn every_range_and_rule_is_checked_and_the_refusal_names_the_chapter() {
        let one = [(0, 1)];
        let party = |members: &[(u8, u8)]| {
            let items: Vec<String> = members
                .iter()
                .map(|(c, l)| format!("{{ character = {c}, level = {l} }}"))
                .collect();
            format!("[{}]", items.join(", "))
        };
        let good_party = party(&one);
        let cases = [
            (
                table("Bad Id", "C", "64", "[1, 2]", &good_party, ""),
                "the id `Bad Id` is not 1 to 32",
            ),
            (
                table("c", "C", "64", "[1, 2]", &good_party, "zeni = 1000"),
                "zeni is 1000, it must be 0 to 999",
            ),
            (table("c", "C", "64", "[1, 2]", "[]", ""), "the party has 0 members: it takes 1 to 9"),
            (
                table("c", "C", "64", "[1, 2]", &party(&[(12, 1)]), ""),
                "character is 12, it must be 0 to 11",
            ),
            (
                table("c", "C", "64", "[1, 2]", &party(&[(0, 0)]), ""),
                "level is 0, it must be 1 to 100",
            ),
            (
                table("c", "C", "64", "[1, 2]", &party(&[(0, 1), (0, 2)]), ""),
                "character 0 is in the party twice",
            ),
            (
                table("c", "C", "64", "[1, 2]", &good_party, "flags = [128]"),
                "flag is 128, it must be 0 to 127",
            ),
            (
                table("c", "C", "64", "[1, 2]", &good_party, "flagx = [2048]"),
                "extended flag is 2048, it must be 0 to 2047",
            ),
            (
                table(
                    "c",
                    "C",
                    "64",
                    "[1, 2]",
                    &good_party,
                    "items = [{ object = 256, count = 1 }]",
                ),
                "object is 256, it must be 0 to 255",
            ),
            (
                table("c", "C", "64", "[1, 2]", &good_party, "items = [{ object = 1, count = 0 }]"),
                "count is 0, it must be 1 to 24",
            ),
            (
                table(
                    "c",
                    "C",
                    "64",
                    "[1, 2]",
                    &good_party,
                    "items = [{ object = 1, count = 24 }, { object = 2, count = 1 }]",
                ),
                "the items are 25 entries: the list holds 24",
            ),
            (table("c", "C", "64", "[1, 2, 3]", &good_party, ""), "leader takes x and y"),
            (
                table("c", "C", "64", "[70000, 2]", &good_party, ""),
                "leader is 70000, it must be 0 to 65535",
            ),
            // `follower = [1, 2]`: the screen would be drawn from columns the map's load never built.
            (
                table("c", "C", "64", "[536, 312]", &good_party, ""),
                "the follower (1, 2) does not fit the leader (536, 312)",
            ),
            (table("c", "C", "50", "[1, 2]", &good_party, ""), "map 50 is a town screen"),
            (table("c", "C", "128", "[1, 2]", &good_party, ""), "map is 128, it must be 0 to 127"),
            (table("c", "  ", "64", "[1, 2]", &good_party, ""), "the name is empty"),
        ];
        for (text, expected) in cases {
            let message = refusal(&text);
            assert!(message.contains(expected), "{expected}: {message}");
            assert!(message.starts_with("chapter 1"), "the chapter is named: {message}");
        }
        assert!(refusal("[[chapter]]\nid = \"a\"\nname = \"a\"\nmap = 0\nleader = [1,1]\nfollower = [1,1]\nparty = [{ character = 0, level = 1 }]\nextra = 1\n")
            .contains("unknown field"), "an unknown key is refused");
        assert!(refusal("[other]\nx = 1\n").contains("is not `chapter`"));
        assert!(refusal("chapter = 3\n").contains("is not a list"));
        assert!(
            refusal("[[chapter]]\nid = \"a\"\n").contains("chapter 1"),
            "a missing key names the chapter"
        );
        let twice = format!(
            "{}{}",
            table("c", "C", "64", "[1, 2]", &good_party, ""),
            table("c", "D", "64", "[1, 2]", &good_party, "")
        );
        assert!(
            refusal(&twice).contains("given twice in this file"),
            "the id is unique in the file"
        );
    }

    #[test]
    fn ids_are_one_to_thirty_two_of_the_allowed_characters() {
        assert!(valid_id("androids"));
        assert!(valid_id("a_2"));
        assert!(valid_id(&"a".repeat(32)));
        assert!(!valid_id(""));
        assert!(!valid_id(&"a".repeat(33)));
        assert!(!valid_id("Androids"));
        assert!(!valid_id("a-b"), "a dash is not allowed: the id names a folder");
        assert!(!valid_id("a b"));
    }

    fn set_of(entries: &[(&str, &str, u8)]) -> Vec<(String, String, Chapter)> {
        entries
            .iter()
            .map(|&(pack, id, map)| {
                let text = format!(
                    "[[chapter]]\nid = \"{id}\"\nname = \"x\"\nmap = {map}\nleader = [1, 1]\nfollower = [1, 1]\nparty = [{{ character = 0, level = 1 }}]\n"
                );
                (pack.to_owned(), "chapters.toml".to_owned(), parse(&text).unwrap().remove(0))
            })
            .collect()
    }

    #[test]
    fn a_set_refuses_an_id_given_twice_and_a_map_that_is_no_room_of_the_set() {
        let set = set_of(&[
            ("a.pack", "androids", 64),
            ("b.pack", "androids", 0),
            ("b.pack", "other", 65),
        ]);
        let refusals = set_refusals(&set, &[(64, &[][..])]);
        assert_eq!(refusals.len(), 2, "{refusals:?}");
        assert_eq!(
            refusals[0],
            (
                "b.pack".to_owned(),
                "chapters.toml".to_owned(),
                ChapterError::Duplicate {
                    id: "androids".into(),
                    first: "a.pack".into(),
                    second: "b.pack".into()
                }
            )
        );
        assert_eq!(
            refusals[1],
            (
                "b.pack".to_owned(),
                "chapters.toml".to_owned(),
                ChapterError::MissingMap { id: "other".into(), map: 65 }
            )
        );
        assert_eq!(set_refusals(&set_of(&[("a.pack", "x", 64)]), &[(64, &[][..])]), Vec::new());
        assert_eq!(
            set_refusals(&set_of(&[("a.pack", "x", 47)]), &[]),
            Vec::new(),
            "an original map needs no pack"
        );
    }

    #[test]
    fn a_chapter_that_needs_another_waits_for_that_chapters_completion() {
        let text = "[[chapter]]\nid = \"next\"\nname = \"Next\"\nneeds_chapter = \"trunks\"\nmap = 0\n\
                    leader = [1, 2]\nfollower = [1, 2]\nparty = [{ character = 0 }]\n";
        let next = parse(text).unwrap().remove(0);
        assert_eq!(next.needs_chapter.as_deref(), Some("trunks"));
        let done = |id: &str| id == "trunks";
        assert!(!unlocked(&next, true, |_| false, false), "the game's completion is not enough");
        assert!(unlocked(&next, false, done, false));
        assert!(unlocked(&next, false, |_| false, true), "the cheat unlocks it");
        // It must be another chapter of the set.
        assert!(refusal(&text.replace("\"trunks\"", "\"next\"")).contains("needs_chapter"));
        assert!(refusal(&text.replace("\"trunks\"", "\"No Id\"")).contains("needs_chapter"));
        let listed = [("p".to_owned(), "chapters.toml".to_owned(), next)];
        let errors = set_refusals(&listed, &[]);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].2.to_string().contains("`trunks`"), "{}", errors[0].2);
    }

    #[test]
    fn a_chapter_is_unlocked_by_the_completion_or_by_a_cheat_only_when_it_waits() {
        let chapters = parse(EXAMPLE).unwrap();
        let (waits, free) = (&chapters[0], &chapters[1]);
        let none = |_: &str| false;
        assert!(!unlocked(waits, false, none, false), "a chapter that waits is locked at first");
        assert!(unlocked(waits, true, none, false), "the completion unlocks it");
        assert!(unlocked(waits, false, none, true), "the cheat unlocks it");
        assert!(
            unlocked(free, false, none, false),
            "a chapter that does not wait is always offered"
        );
    }

    #[test]
    fn a_description_is_optional_and_kept_as_written() {
        let text = "[[chapter]]\nid = \"one\"\nname = \"One\"\ndescription = \"Goku's start.\"\nmap = 64\n\
                    leader = [1, 2]\nfollower = [1, 2]\nparty = [{ character = 0, level = 1 }]\n";
        assert_eq!(parse(text).unwrap()[0].description, "Goku's start.");
        assert_eq!(parse(EXAMPLE).unwrap()[0].description, "", "a file without one gives none");
    }

    #[test]
    fn the_slot_holds_the_party_map_positions_flags_money_and_items() {
        let chapters = parse(EXAMPLE).unwrap();
        let synthesized = synthesize(&FakeTables::default(), &chapters[0], &Source::Fresh).unwrap();
        let save = &synthesized.save;
        assert_eq!(save.status(0), Ok(SlotStatus::Good), "the checksum and the mark are valid");
        assert_eq!(save.status(1), Ok(SlotStatus::Empty));
        let slot = save.slot(0).unwrap();
        assert_eq!(slot.map_id(), 64);
        assert_eq!(slot.party(), [0, 1]);
        assert_eq!(slot.record(0).unwrap().level(), 30);
        assert_eq!(slot.record(1).unwrap().level(), 20);
        assert_eq!(slot.record(1).unwrap().byte_0e(), 2, "the join order is the record's");
        assert_eq!(slot.leader(), Position { x: 1024, y: 768 });
        assert_eq!(slot.follower(), Position { x: 896, y: 648 });
        assert!(slot.flag(3) && slot.flag(29) && !slot.flag(4));
        assert_eq!(slot.zeni(), 200);
        assert_eq!(
            slot.items(),
            [Item { id: 5, attr: 0x45 }, Item { id: 5, attr: 0x45 }, Item { id: 5, attr: 0x45 }]
        );
        assert_eq!(slot.page()[COUNTDOWN_AT], 0, "map 64 is a pack map: no countdown");
        let flagx = synthesized.flagx.expect("the chapter sets an extended flag");
        assert_eq!(flagx.len(), FLAGX_BYTES);
        assert_eq!(flagx[0], 0x02, "extended flag 1 is bit 1 of byte 0");
        assert_eq!(&save.as_bytes()[0x100 + MARK_OFFSET..0x100 + MARK_OFFSET + 8], &MARK);
    }

    #[test]
    fn a_chapter_without_extended_flags_has_no_sidecar_bytes_and_a_countdown_map_has_its_byte() {
        let chapters = parse(EXAMPLE).unwrap();
        let plain = synthesize(&FakeTables::default(), &chapters[1], &Source::Fresh).unwrap();
        assert_eq!(plain.flagx, None);
        let slot = plain.save.slot(0).unwrap();
        assert_eq!(slot.map_id(), 0);
        assert_eq!(slot.page()[COUNTDOWN_AT], 0x0A, "map 0 has the research's countdown");
        let original =
            parse(&table("c", "C", "9", "[1, 2]", "[{ character = 0, level = 1 }]", "")).unwrap();
        let nine = synthesize(&FakeTables::default(), &original[0], &Source::Fresh).unwrap();
        assert_eq!(
            nine.save.slot(0).unwrap().page()[COUNTDOWN_AT],
            0x09,
            "map 9 has the research's countdown"
        );
    }

    #[test]
    fn a_record_the_tables_refuse_names_the_chapter() {
        let mut chapter = parse(EXAMPLE).unwrap().remove(1);
        chapter.party = vec![Member { character: 2, level: Some(49) }];
        let error = synthesize(&FakeTables::default(), &chapter, &Source::Fresh).unwrap_err();
        assert_eq!(
            error,
            ChapterError::Synthesis {
                id: "plain_start".into(),
                problem: "character 2 at level 49 is not in the table".into()
            }
        );
    }

    /// A `[[chapter.cast]]` on slot `slot` with unit `unit`, face `face`, cap `cap` and the extra lines `extra`.
    fn cast(slot: u8, name: &str, face: u8, unit: u8, cap: u16, extra: &str) -> String {
        format!(
            "[[chapter.cast]]\nslot = {slot}\nname = \"{name}\"\nface = {face}\nunit = {unit}\ncap = {cap}\n{extra}"
        )
    }

    const CURVE: &str = "[chapter.cast.curve]\nhp = { a = 80, b = 10, c = 1 }\nki = { a = 4, b = 0, c = 1 }\n\
                         bp = { a = 0, b = 100, c = 1 }\nexp = { a = -10, b = 10, c = 1 }\ntie = 7\n";

    /// A chapter `c` with a party of `party` and the cast tables `casts`.
    fn with_cast(party: &str, casts: &[String]) -> String {
        let mut text = table("c", "C", "64", "[1, 2]", party, "");
        for one in casts {
            text.push_str(one);
        }
        text
    }

    const TRUNKS_AT_3: &str = "[{ character = 9, level = 3 }]";

    #[test]
    fn a_cast_slot_parses() {
        let text = with_cast(TRUNKS_AT_3, &[cast(9, "Trunks", 107, 107, 100, CURVE)]);
        let chapters = parse(&text).unwrap();
        let [slot] = chapters[0].cast.as_slice() else { panic!("one cast slot") };
        assert_eq!((slot.slot, slot.name.as_str(), slot.face, slot.unit), (9, "Trunks", 107, 107));
        assert_eq!(slot.cap, 100);
        let level_3 = slot.levels.row(3).unwrap();
        assert_eq!((level_3.hp, level_3.bp, level_3.exp, level_3.tie), (110, 300, 20, 7));
        assert!(parse(EXAMPLE).unwrap()[0].cast.is_empty(), "the default is no cast");
    }

    #[test]
    fn a_cast_slot_twice_is_refused() {
        let casts = [cast(9, "Trunks", 107, 107, 48, CURVE), cast(9, "Goten", 108, 108, 48, CURVE)];
        let text = refusal(&with_cast(TRUNKS_AT_3, &casts));
        assert!(
            text.contains("chapter `c`") && text.contains("cast slot 9 is given twice"),
            "{text}"
        );
    }

    #[test]
    fn every_rule_of_a_cast_slot_is_checked() {
        let one = |slot: String| refusal(&with_cast(TRUNKS_AT_3, &[slot]));
        let cases = [
            (one(cast(12, "T", 1, 1, 48, CURVE)), "cast slot is 12, it must be 0 to 11"),
            (one(cast(9, "Sixteen letters!", 1, 1, 48, CURVE)), "length of the name"),
            (one(cast(9, "", 1, 1, 48, CURVE)), "the name is empty"),
            (one(cast(9, "T", 1, 255, 48, CURVE)), "unit is 255, it must be 0 to 127"),
            (one(cast(9, "T", 1, 128, 48, CURVE)), "unit is 128, it must be 0 to 127"),
            (one(cast(9, "T", 1, 74, 48, CURVE)), "unit 74 is the temporary"),
            (one(cast(9, "T", 1, 107, 1000, CURVE)), "cap is 1000, it must be 1 to 999"),
            (one(cast(9, "T", 1, 107, 48, "")), "cast slot 9: give its level rows"),
            (one(cast(9, "T", 1, 107, 2, CURVE)), "level 3 is over the cap 2 of its cast slot"),
        ];
        for (text, expected) in cases {
            assert!(text.contains(expected), "{text} lacks {expected}");
        }
        let casts = [cast(9, "T", 1, 107, 48, CURVE), cast(10, "G", 1, 107, 48, CURVE)];
        let text = refusal(&with_cast(TRUNKS_AT_3, &casts));
        assert!(text.contains("unit 107 is in the cast twice"), "{text}");
    }

    #[test]
    fn the_record_of_a_cast_member_is_the_casts_and_not_the_games() {
        // The fake tables have no character 9: the record comes from the cast alone.
        let text = with_cast(TRUNKS_AT_3, &[cast(9, "Trunks", 107, 107, 48, CURVE)]);
        let chapter = parse(&text).unwrap().remove(0);
        let save = synthesize(&FakeTables::default(), &chapter, &Source::Fresh).unwrap().save;
        let record = save.slot(0).unwrap().record(9).unwrap();
        assert_eq!((record.unit_id(), record.character_id(), record.level()), (107, 9, 3));
        // BP and KI are the sums of the rows up to the level, HP, EXP and the tie byte the level's row.
        assert_eq!((record.bp(), record.max_ki(), record.ki()), (600, 12, 12));
        assert_eq!((record.max_hp(), record.hp(), record.exp()), (110, 110, 20));
        assert_eq!((record.byte_0e(), record.flags()), (7, 0xC0));
    }

    /// A main save whose slot 2 (index 1) holds `members` as `(character, record level, wide level)`, the party in that
    /// order, and, when `with_sidecar`, its sidecar: each wide level, with an EXP high byte of 1 and a BP high part of 2
    /// for a member whose wide level is over 99.
    fn main_save(members: &[(u8, u8, u16)], with_sidecar: bool) -> Source {
        let mut slot = Slot::empty();
        let mut levels = vec![0_u8; LEVEL_BYTES];
        let mut high = vec![0_u8; HIGH_BYTES];
        for (position, &(character, level, wide)) in members.iter().enumerate() {
            let mut record = Record::blank();
            record.set_flags(0xC0);
            record.set_character_id(character);
            record.set_level(level);
            record.set_bp(1000 + u32::from(character));
            record.set_exp(2000 + u32::from(character));
            record.set_max_hp(300);
            record.set_hp(7);
            record.set_max_ki(40);
            record.set_ki(3);
            slot.set_record(character, &record).unwrap();
            let at = 2 * usize::from(character);
            levels[at..at + 2].copy_from_slice(&wide.to_le_bytes());
            levels[24 + usize::from(character)] = u8::from(wide > 99);
            high[2 * position] = u8::from(wide > 99) * 2;
        }
        let ids: Vec<u8> = members.iter().map(|member| member.0).collect();
        slot.set_party(&ids).unwrap();
        slot.set_zeni(999).unwrap();
        slot.set_items(&[Item { id: 9, attr: 1 }]).unwrap();
        let mut save = SaveFile::blank();
        save.set_slot(1, &slot).unwrap();
        let sram = save.as_bytes().to_vec();
        let mods = with_sidecar.then(|| {
            let mut sidecar = ModsSidecar::empty();
            let state = ModState { high: Some(high), levels: Some(levels), ..ModState::default() };
            sidecar.store(1, checksum_of(&sram, 1), state);
            sidecar.to_bytes()
        });
        Source::Save { sram, mods, bag: None, slot: 1 }
    }

    /// A chapter of the characters `party`, none with a level of its own, and the extra lines `extra`.
    #[test]
    fn a_start_from_a_save_adds_its_money_and_its_items_but_the_storys_to_the_chapters() {
        let chapter = levelless(
            &[1],
            "zeni = 200
join_below = 3
items = [{ object = 1, count = 2 }]
",
        );
        assert_eq!(chapter.join_below, Some(3));
        let Source::Save { sram, .. } = main_save(&[(1, 60, 0)], false) else { unreachable!() };
        let mut file = SaveFile::from_bytes(&sram).unwrap();
        let mut slot = file.slot(1).unwrap();
        slot.set_zeni(300).unwrap();
        // With the test's attributes (object + $40): 1 and 2 are taken; 4 cannot be dropped, 20 is one the story hands
        // out, 33 is a Dragon Ball and 255 is unknown to the tables.
        let entry = |id: u8| (Item { id, attr: 0 }, 0);
        let list: Vec<(Item, u16)> = [1, 4, 20, 33, 2, 255].map(entry).to_vec();
        slot.set_item_list(&list).unwrap();
        file.set_slot(1, &slot).unwrap();
        let sram = file.as_bytes().to_vec();
        let source = Source::Save { sram: sram.clone(), mods: None, bag: None, slot: 1 };
        let start = synthesize(&FakeTables::default(), &chapter, &source).unwrap();
        let got = start.save.slot(0).unwrap();
        assert_eq!(got.zeni(), 500);
        let kept = start.bag.as_ref().unwrap();
        assert_eq!((kept.units_of(1), kept.units_of(2), kept.units()), (3, 1, 4));
        assert_eq!(got.items().iter().map(|item| item.id).collect::<Vec<_>>(), [1, 2]);

        // The save's bag holds more than its list shows, and the start's bag takes it, as far as it has slots.
        let mut theirs = Bag::new(Rules::default());
        for _ in 0..150 {
            let _ = theirs.add(2, 0, Class::of(2, false));
        }
        for object in 64..130 {
            let _ = theirs.add(object, 0, Class::of(object, false));
        }
        let mut sidecar = bag::Sidecar::empty();
        sidecar.store(1, checksum_of(&sram, 1), &theirs);
        let source = Source::Save { sram, mods: None, bag: Some(sidecar.to_bytes()), slot: 1 };
        let start = synthesize(&FakeTables::default(), &chapter, &source).unwrap();
        let kept = start.bag.as_ref().unwrap();
        assert_eq!(
            (kept.units_of(1), kept.units_of(2)),
            (2, 150),
            "the chapter's own and the save's"
        );
        assert!(kept.stacks().len() <= usize::from(bag::SLOTS));
        let written = bag::Sidecar::from_bytes(&start.bag_sidecar().unwrap()).unwrap();
        let checksum = checksum_of(start.save.as_bytes(), 0);
        assert_eq!(written.bag_for(0, checksum), Some(kept));
        assert!(start.save.slot(0).unwrap().items().len() <= ITEM_SLOTS);

        let fresh = synthesize(&FakeTables::default(), &chapter, &Source::Fresh).unwrap();
        assert_eq!((fresh.save.slot(0).unwrap().zeni(), fresh.bag_sidecar()), (200, None));
    }

    fn levelless(party: &[u8], extra: &str) -> Chapter {
        let members: Vec<String> = party.iter().map(|c| format!("{{ character = {c} }}")).collect();
        let text = table("c", "C", "64", "[1, 2]", &format!("[{}]", members.join(", ")), extra);
        parse(&text).unwrap().remove(0)
    }

    /// Tables whose characters go to level 999, as a set with `level_cap`.
    const CAPPED_999: FakeTables = FakeTables { cap: 999 };

    fn level_of(synthesized: &Synthesized, character: u8) -> u8 {
        synthesized.save.slot(0).unwrap().record(character).unwrap().level()
    }

    #[test]
    fn a_chapters_save_starts_with_a_hand_of_five_cards_two_of_them_hitsu() {
        let synthesized =
            synthesize(&FakeTables::default(), &levelless(&[0], ""), &Source::Fresh).unwrap();
        let hand = synthesized.save.slot(0).unwrap().hand();
        assert!(hand.iter().all(|card| card.position != 0 && card.flag == 0), "{hand:?}");
        assert!(hand.iter().all(|card| card.values.iter().all(|v| (1..=8).contains(v))));
        assert_eq!(hand.iter().filter(|card| card.symbol == HITSU).count(), 2);
    }

    #[test]
    fn fresh_start_is_level_48() {
        let chapter = levelless(&[0, 1, 2], "");
        let synthesized = synthesize(&FakeTables::default(), &chapter, &Source::Fresh).unwrap();
        assert_eq!([0, 1, 2].map(|c| level_of(&synthesized, c)), [48, 48, 48]);
        assert_eq!(synthesized.sidecar(), None, "no flag and nothing wide: no sidecar");
        // A chapter that says its fighters go wide has the wide-BP block from the start, with nothing in it.
        let wide = levelless(
            &[0, 1, 2],
            "wide_bp = true
",
        );
        let synthesized = synthesize(&FakeTables::default(), &wide, &Source::Fresh).unwrap();
        assert_eq!(synthesized.high, Some(vec![0; HIGH_BYTES]));
        assert!(synthesized.sidecar().is_some(), "the wide block makes the sidecar");
        // A character whose table ends below 48 starts at its end.
        let synthesized = synthesize(&FakeTables { cap: 3 }, &chapter, &Source::Fresh).unwrap();
        assert_eq!(level_of(&synthesized, 0), 3);
    }

    #[test]
    fn from_a_save_copies_levels_with_a_floor_of_48() {
        let chapter = levelless(&[1, 2], "zeni = 7\n");
        let source = main_save(&[(2, 60, 0), (1, 30, 0)], true);
        let synthesized = synthesize(&CAPPED_999, &chapter, &source).unwrap();
        let slot = synthesized.save.slot(0).unwrap();
        let (gohan, piccolo) = (slot.record(1).unwrap(), slot.record(2).unwrap());
        assert_eq!((gohan.level(), piccolo.level()), (48, 60));
        assert_eq!(gohan.max_hp(), 480, "raised: the table's record at 48");
        assert_eq!((piccolo.bp(), piccolo.exp()), (1002, 2002), "copied");
        assert_eq!((piccolo.max_hp(), piccolo.hp()), (300, 300), "HP full");
        assert_eq!((piccolo.max_ki(), piccolo.ki()), (40, 40), "KI full");
        assert_eq!(slot.zeni(), 999, "the save's 999 and the chapter's 7, at most 999");
        assert_eq!(slot.items(), [Item { id: 9, attr: 0x49 }], "the save's item");
        assert_eq!(slot.party(), [1, 2], "and the party");
    }

    #[test]
    fn from_a_save_the_wide_levels_go_to_the_chapters_sidecar() {
        let chapter = levelless(&[1, 2], "flagx = [1]\n");
        // Piccolo is first in the main party and second in the chapter's: his BP's high part moves with him.
        let source = main_save(&[(2, 99, 120), (1, 30, 0)], true);
        let synthesized = synthesize(&CAPPED_999, &chapter, &source).unwrap();
        assert_eq!(level_of(&synthesized, 2), 99, "the record's byte stops at 99");
        let bytes = synthesized.sidecar().expect("a sidecar");
        let sidecar = ModsSidecar::from_bytes(&bytes).unwrap();
        let state = sidecar.entry_for(0, checksum_of(synthesized.save.as_bytes(), 0)).unwrap();
        let levels = state.levels.as_ref().unwrap();
        assert_eq!(&levels[4..6], 120_u16.to_le_bytes());
        assert_eq!(levels[24 + 2], 1, "the EXP's high byte");
        assert_eq!(&levels[2..4], 48_u16.to_le_bytes());
        let high = state.high.as_ref().unwrap();
        assert_eq!((high[0], high[2]), (0, 2), "the BP's high part, by the chapter's position");
        assert_eq!(state.flags.as_ref().map(|flags| flags[0]), Some(2));
    }

    #[test]
    fn levels_over_the_cap_stop_at_the_cap() {
        // No `level_cap` in the set: the tables end at 48, and the save's Piccolo is at 60, or at a wide 120.
        for source in [main_save(&[(2, 60, 0)], true), main_save(&[(2, 99, 120)], true)] {
            let synthesized =
                synthesize(&FakeTables::default(), &levelless(&[2], ""), &source).unwrap();
            let piccolo = synthesized.save.slot(0).unwrap().record(2).unwrap();
            assert_eq!((piccolo.level(), piccolo.bp()), (48, 0), "the table's record at 48");
            assert_eq!(synthesized.sidecar(), None);
        }
    }

    #[test]
    fn the_cast_starts_at_the_highest_level() {
        let text = with_cast(
            "[{ character = 9 }, { character = 1 }, { character = 2 }]",
            &[cast(9, "Trunks", 107, 107, 100, CURVE)],
        );
        let chapter = parse(&text).unwrap().remove(0);
        let source = main_save(&[(1, 30, 0), (2, 70, 0)], false);
        let synthesized = synthesize(&CAPPED_999, &chapter, &source).unwrap();
        assert_eq!(level_of(&synthesized, 9), 70);
        let fresh = synthesize(&CAPPED_999, &chapter, &Source::Fresh).unwrap();
        assert_eq!(level_of(&fresh, 9), 48);
        // Never over the cast's cap.
        let text = with_cast(
            "[{ character = 9 }, { character = 2 }]",
            &[cast(9, "Trunks", 107, 107, 55, CURVE)],
        );
        let capped = parse(&text).unwrap().remove(0);
        let synthesized = synthesize(&CAPPED_999, &capped, &source).unwrap();
        assert_eq!(level_of(&synthesized, 9), 55);
    }

    #[test]
    fn a_casts_cap_goes_up_to_999_and_past_row_100_the_law_goes_on() {
        let one = |cap| {
            let text = with_cast(TRUNKS_AT_3, &[cast(9, "Trunks", 107, 107, cap, CURVE)]);
            parse(&text).unwrap().remove(0).cast.remove(0)
        };
        let slot = one(999);
        assert_eq!(slot.cap, 999);
        // CURVE: HP 80 + 10 L, 4 KI and 100 L BP a level, EXP 10 L - 10, tie 7.
        let row_100 =
            Anchor { level: 100, bp: 505_000, ki: 400, max_hp: 1_080, exp: 990, byte_0e: 7 };
        for level in [100, 101, 247, 999] {
            let grown = slot.record(level, 1).unwrap();
            let point = row_100.at(level);
            let record = grown.record;
            assert_eq!((grown.level(), record.level()), (level, 99), "the byte stops at 99");
            let bp = u64::from(grown.wide.bp_high) << 24 | u64::from(record.bp());
            let exp = u64::from(grown.wide.exp_high) << 24 | u64::from(record.exp());
            assert_eq!((bp, exp), (point.bp, point.exp), "level {level}");
            assert_eq!((record.max_hp(), u64::from(record.max_ki())), (point.max_hp, point.ki));
            assert_eq!(record.byte_0e(), point.byte_0e);
        }
        assert!(slot.record(1000, 1).is_err());
        // A cap of 100 or less keeps the level in the record's byte, as before.
        let narrow = one(100).record(100, 1).unwrap();
        assert_eq!((narrow.record.level(), narrow.wide.level), (100, 0));
    }

    /// [`CAPPED_999`] on a chapter's one EXP curve: a level from 48 on begins at `level` million.
    struct Curved;

    impl Tables for Curved {
        fn levels(&self, character: u8) -> Result<(u16, u16), String> {
            CAPPED_999.levels(character)
        }

        fn record(&self, character: u8, level: u16, join_order: u8) -> Result<Grown, String> {
            CAPPED_999.record(character, level, join_order)
        }

        fn exp_start(&self, level: u16) -> Option<u64> {
            (level >= 48).then(|| u64::from(level) * 1_000_000)
        }

        fn item_attribute(&self, object: u8) -> Result<u8, String> {
            CAPPED_999.item_attribute(object)
        }
    }

    #[test]
    fn a_cast_slot_starts_on_the_chapters_exp_curve_and_at_the_partys_wide_level() {
        let text = with_cast(
            "[{ character = 9 }, { character = 2 }]",
            &[cast(9, "Trunks", 107, 107, 999, CURVE)],
        );
        let chapter = parse(&text).unwrap().remove(0);
        let fresh = synthesize(&Curved, &chapter, &Source::Fresh).unwrap();
        let record = fresh.save.slot(0).unwrap().record(9).unwrap();
        // 48 million is two high bytes past the record's 24 bits.
        assert_eq!((record.level(), record.exp()), (48, 48_000_000 - (2 << 24)));
        let source = main_save(&[(2, 99, 247)], true);
        let saved = synthesize(&Curved, &chapter, &source).unwrap();
        assert_eq!(level_of(&saved, 9), 99);
        let bytes = saved.sidecar().expect("a sidecar");
        let sidecar = ModsSidecar::from_bytes(&bytes).unwrap();
        let state = sidecar.entry_for(0, checksum_of(saved.save.as_bytes(), 0)).unwrap();
        let levels = state.levels.as_ref().unwrap();
        assert_eq!(&levels[18..20], 247_u16.to_le_bytes(), "slot 9's wide level");
        assert_eq!(levels[24 + 9], (247_000_000 >> 24) as u8, "slot 9's EXP high byte");
    }

    #[test]
    fn a_roster_character_has_a_record_at_the_chapters_levels_but_is_not_in_the_party() {
        let mut text = with_cast("[{ character = 1 }, { character = 2 }]", &[]);
        text = text.replace(
            "follower = [1, 2]
",
            "follower = [1, 2]
roster = [0, 9]
",
        );
        text.push_str(&cast(9, "Trunks", 107, 107, 100, CURVE));
        let chapter = parse(&text).unwrap().remove(0);
        assert_eq!(chapter.roster, [0, 9]);
        let fresh = synthesize(&CAPPED_999, &chapter, &Source::Fresh).unwrap();
        let slot = fresh.save.slot(0).unwrap();
        assert_eq!(slot.party(), [1, 2], "the party is the party alone");
        for id in [0, 9] {
            let record = slot.record(id).unwrap();
            assert_eq!((record.character_id(), record.level()), (id, 48), "character {id}");
            assert_eq!(record.flags(), 0, "not in use until a scene's join");
        }
        // From a save: copied with the floor, a wide level kept in the sidecar; the cast follows the party's highest.
        let source = main_save(&[(0, 99, 120), (1, 60, 0), (2, 70, 0)], true);
        let saved = synthesize(&CAPPED_999, &chapter, &source).unwrap();
        assert_eq!(level_of(&saved, 0), 99);
        assert_eq!(level_of(&saved, 9), 70, "the party's highest, not the roster's");
        let bytes = saved.sidecar().expect("a sidecar");
        let sidecar = ModsSidecar::from_bytes(&bytes).unwrap();
        let state = sidecar.entry_for(0, checksum_of(saved.save.as_bytes(), 0)).unwrap();
        assert_eq!(&state.levels.as_ref().unwrap()[0..2], 120_u16.to_le_bytes());
        // Goku is not in the party: the high part of his BP is his snapshot's, which a `join` takes.
        let high = state.high.as_ref().unwrap();
        assert_eq!(high[SNAPSHOT_HIGH_AT..SNAPSHOT_HIGH_AT + 2], 2_u16.to_le_bytes());
        let low = saved.save.slot(0).unwrap().record(0).unwrap().bp();
        assert_eq!(u64::from(low) | 2 << 24, main_bp(&source, 0));
    }

    #[test]
    fn a_member_out_of_the_party_brings_his_whole_bp_from_the_main_save() {
        let mut high = vec![0_u8; HIGH_BYTES];
        high[SNAPSHOT_HIGH_AT + 6..SNAPSHOT_HIGH_AT + 8].copy_from_slice(&3_u16.to_le_bytes());
        let state = ModState { high: Some(high), ..ModState::default() };
        let saved = Saved { slot: Slot::empty(), state, chapter: false, key: (0, 0) };
        assert_eq!(saved.wide_of(3).bp_high, 3);
    }

    /// The whole BP of character `id` in the main save of `source`.
    fn main_bp(source: &Source, id: u8) -> u64 {
        let Source::Save { sram, mods, slot, .. } = source else { panic!("a save") };
        let saved = Saved::read(sram, mods.as_deref(), *slot).unwrap();
        let member = saved.member(id).unwrap();
        u64::from(member.record.bp()) | u64::from(member.wide.bp_high) << 24
    }

    #[test]
    fn the_start_gives_at_least_the_floor_of_the_tables() {
        // Character 0 has a floor: 100 BP a level, and from level 60 on a BP past the record's 24 bits.
        struct Floored;
        impl Tables for Floored {
            fn levels(&self, character: u8) -> Result<(u16, u16), String> {
                CAPPED_999.levels(character)
            }
            fn record(&self, character: u8, level: u16, join_order: u8) -> Result<Grown, String> {
                CAPPED_999.record(character, level, join_order)
            }
            fn floor(&self, character: u8, level: u16) -> Result<Option<Floor>, String> {
                let bp = if level >= 60 { 3 << 24 | 5 } else { 100 * u64::from(level) };
                Ok((character == 0).then_some(Floor { bp, max_hp: 7_000, max_ki: 30 }))
            }
            fn item_attribute(&self, object: u8) -> Result<u8, String> {
                CAPPED_999.item_attribute(object)
            }
        }
        let chapter = levelless(&[0, 1], "");
        let fresh = synthesize(&Floored, &chapter, &Source::Fresh).unwrap();
        let slot = fresh.save.slot(0).unwrap();
        let goku = slot.record(0).unwrap();
        assert_eq!((goku.bp(), goku.max_hp(), goku.hp()), (4_800, 7_000, 7_000));
        assert_eq!((goku.max_ki(), goku.ki()), (30, 30));
        let gohan = slot.record(1).unwrap();
        assert_eq!((gohan.max_hp(), gohan.bp()), (480, 0), "no floor");
        // From a save at 60: the copied values stand where they are higher, and a wide floor goes to the sidecar.
        let source = main_save(&[(0, 60, 0), (1, 60, 0)], true);
        let saved = synthesize(&Floored, &chapter, &source).unwrap();
        let goku = saved.save.slot(0).unwrap().record(0).unwrap();
        assert_eq!((goku.bp(), goku.max_hp(), goku.max_ki()), (5, 7_000, 40));
        let sidecar = ModsSidecar::from_bytes(&saved.sidecar().unwrap()).unwrap();
        let state = sidecar.entry_for(0, checksum_of(saved.save.as_bytes(), 0)).unwrap();
        assert_eq!(state.high.as_ref().unwrap()[0..2], 3_u16.to_le_bytes());
    }

    #[test]
    fn a_cast_slot_past_24_bits_keeps_its_battle_powers_high_part() {
        // 200 000 BP a level: level 100 is 20 000 000, past 16 777 215.
        let curve =
            CURVE.replace("bp = { a = 0, b = 100, c = 1 }", "bp = { a = 0, b = 200000, c = 0 }");
        assert_ne!(curve, CURVE);
        let text = with_cast("[{ character = 9 }]", &[cast(9, "Trunks", 107, 107, 100, &curve)]);
        let chapter = parse(&text).unwrap().remove(0);
        let grown = chapter.cast[0].record(100, 1).unwrap();
        let bp = u64::from(grown.wide.bp_high) << 24 | u64::from(grown.record.bp());
        assert_eq!((grown.wide.bp_high, bp), (1, 20_000_000));
    }

    #[test]
    fn a_roster_character_is_checked() {
        let one = |roster: &str| {
            refusal(&table(
                "c",
                "C",
                "64",
                "[1, 2]",
                "[{ character = 1 }]",
                &format!("roster = {roster}"),
            ))
        };
        for (text, expected) in [
            (one("[12]"), "roster character is 12, it must be 0 to 11"),
            (one("[0, 0]"), "character 0 is in the roster twice"),
            (one("[1]"), "character 1 is in the party and in the roster"),
        ] {
            assert!(text.contains(expected), "{text} lacks {expected}");
        }
    }

    #[test]
    fn a_character_who_never_joined_the_save_starts_at_48() {
        let source = main_save(&[(1, 60, 0)], false);
        let synthesized = synthesize(&CAPPED_999, &levelless(&[2], ""), &source).unwrap();
        assert_eq!(level_of(&synthesized, 2), 48);
    }

    #[test]
    fn a_slot_without_a_game_is_refused() {
        let Source::Save { sram, .. } = main_save(&[(1, 60, 0)], false) else { unreachable!() };
        for (slot, expected) in [(0, "slot 1 of the saved game holds no game"), (3, "slot 4")] {
            let source = Source::Save { sram: sram.clone(), mods: None, bag: None, slot };
            let error = synthesize(&FakeTables::default(), &levelless(&[1], ""), &source)
                .unwrap_err()
                .to_string();
            assert!(error.contains(expected), "{error}");
        }
        let short = Source::Save { sram: vec![0; 3], mods: None, bag: None, slot: 0 };
        assert!(synthesize(&FakeTables::default(), &levelless(&[1], ""), &short).is_err());
    }

    #[test]
    fn an_old_chapter_save_still_loads() {
        // The sidecar a build without the levels wrote beside a chapter's slot: the flags alone.
        let chapter = parse(EXAMPLE).unwrap().remove(0);
        let synthesized = synthesize(&FakeTables::default(), &chapter, &Source::Fresh).unwrap();
        let bytes = synthesized.sidecar().expect("the example sets an extended flag");
        let old = ModsSidecar::from_bytes(&bytes).unwrap();
        assert_eq!(old.saves.len(), 1);
        let state = &old.saves[0].state;
        assert_eq!((state.levels.as_ref(), state.high.as_ref()), (None, None));
        // And such a save is a source like any other.
        let source = Source::Save {
            sram: synthesized.save.as_bytes().to_vec(),
            mods: Some(bytes),
            bag: None,
            slot: 0,
        };
        let again = synthesize(&FakeTables::default(), &chapter, &source).unwrap();
        assert_eq!(level_of(&again, 0), 48, "level 30 is raised to the floor");
    }

    /// A character of a chapter's save: the id, the unit, the record's level byte, the wide level (0: none) and the high
    /// part of the BP.
    type Kept = (u8, u8, u8, u16, u16);

    /// A chapter's save: in each slot given, the `party`'s records (the BP's high part by party position) and those of
    /// the characters `out` of it (the high part in the snapshot's).
    fn chapter_save(slots: &[(usize, &[Kept], &[Kept])]) -> Source {
        let mut save = SaveFile::blank();
        let mut states = Vec::new();
        for &(index, party, out) in slots {
            let mut slot = Slot::empty();
            let mut levels = vec![0_u8; LEVEL_BYTES];
            let mut high = vec![0_u8; HIGH_BYTES];
            let places = party.iter().enumerate().map(|(position, kept)| (2 * position, kept));
            let snapshots =
                out.iter().map(|kept| (SNAPSHOT_HIGH_AT + 2 * usize::from(kept.0), kept));
            for (high_at, &(character, unit, level, wide, bp_high)) in places.chain(snapshots) {
                let mut record = Record::blank();
                record.set_flags(0xC0);
                record.set_unit_id(unit);
                record.set_character_id(character);
                record.set_level(level);
                record.set_bp(1000 + u32::from(character));
                record.set_exp(2000 + u32::from(character));
                record.set_max_hp(300);
                record.set_hp(7);
                record.set_max_ki(40);
                record.set_ki(3);
                slot.set_record(character, &record).unwrap();
                let at = 2 * usize::from(character);
                levels[at..at + 2].copy_from_slice(&wide.to_le_bytes());
                levels[2 * ROSTER_LEN + usize::from(character)] = u8::from(wide > 99);
                high[high_at..high_at + 2].copy_from_slice(&bp_high.to_le_bytes());
            }
            let ids: Vec<u8> = party.iter().map(|kept| kept.0).collect();
            slot.set_party(&ids).unwrap();
            save.set_slot(index, &slot).unwrap();
            states.push((
                index,
                ModState { high: Some(high), levels: Some(levels), ..ModState::default() },
            ));
        }
        let sram = save.as_bytes().to_vec();
        let mut sidecar = ModsSidecar::empty();
        for (index, state) in states {
            sidecar.store(index as u8, checksum_of(&sram, index), state);
        }
        Source::Chapter { sram, mods: Some(sidecar.to_bytes()), bag: None }
    }

    /// A chapter with Trunks cast in slot 9 (unit 105), Goku in the roster and the extra keys `keys`.
    fn after_trunks(keys: &str) -> Chapter {
        let mut text = table(
            "next",
            "Next",
            "64",
            "[1, 2]",
            "[{ character = 1 }, { character = 2 }, { character = 9 }]",
            &format!("roster = [0]\n{keys}"),
        );
        text.push_str(&cast(9, "Trunks", 107, 105, 100, CURVE));
        parse(&text).unwrap().remove(0)
    }

    fn wide_level_kept(synthesized: &Synthesized, character: usize) -> u16 {
        let levels = synthesized.levels.as_ref().expect("wide levels");
        u16::from_le_bytes([levels[2 * character], levels[2 * character + 1]])
    }

    #[test]
    fn the_level_floor_is_48_unless_the_chapter_gives_one() {
        assert_eq!(levelless(&[1], "").level_floor, 48);
        assert_eq!(levelless(&[1], "level_floor = 60").level_floor, 60);
        for floor in [0, 101] {
            let text = table(
                "c",
                "C",
                "64",
                "[1, 2]",
                "[{ character = 1 }]",
                &format!("level_floor = {floor}"),
            );
            let why = refusal(&text);
            assert!(why.contains("level_floor") && why.contains("1 to 100"), "{why}");
        }
    }

    #[test]
    fn the_floor_is_the_new_start_of_a_member_without_a_level_and_raises_a_saves() {
        let text = table(
            "c",
            "C",
            "64",
            "[1, 2]",
            "[{ character = 0, level = 20 }, { character = 1 }]",
            "roster = [2]\nlevel_floor = 60",
        );
        let chapter = parse(&text).unwrap().remove(0);
        let fresh = synthesize(&CAPPED_999, &chapter, &Source::Fresh).unwrap();
        assert_eq!([0, 1, 2].map(|c| level_of(&fresh, c)), [20, 60, 60]);
        // From the main save: 55 is raised, 70 stays, and a character who never joined starts at the floor.
        let source = main_save(&[(0, 55, 0), (1, 70, 0)], false);
        let saved = synthesize(&CAPPED_999, &chapter, &source).unwrap();
        assert_eq!([0, 1, 2].map(|c| level_of(&saved, c)), [60, 70, 60]);
        // A set whose tables end below the floor stops at their end.
        let short = synthesize(&FakeTables::default(), &chapter, &source).unwrap();
        assert_eq!(level_of(&short, 0), 48);
    }

    #[test]
    fn from_a_chapters_save_the_levels_are_copied_wide_ones_too_with_the_floor() {
        // The end of the Trunks chapter: Goku is out of the party, Gohan is past 99, Piccolo is below the floor.
        let source = chapter_save(&[(
            0,
            &[(1, 1, 99, 120, 2), (2, 2, 55, 0, 0), (9, 105, 80, 0, 1)],
            &[(0, 0, 99, 110, 3)],
        )]);
        let synthesized =
            synthesize(&CAPPED_999, &after_trunks("level_floor = 60"), &source).unwrap();
        let slot = synthesized.save.slot(0).unwrap();
        let gohan = slot.record(1).unwrap();
        assert_eq!((gohan.level(), gohan.bp(), gohan.exp()), (99, 1001, 2001));
        assert_eq!((gohan.max_hp(), gohan.hp(), gohan.max_ki(), gohan.ki()), (300, 300, 40, 40));
        assert_eq!(wide_level_kept(&synthesized, 1), 120);
        assert_eq!(
            synthesized.levels.as_ref().unwrap()[2 * ROSTER_LEN + 1],
            1,
            "the EXP's high byte"
        );
        let piccolo = slot.record(2).unwrap();
        assert_eq!((piccolo.level(), piccolo.max_hp()), (60, 600), "the tables' record at 60");
        // Trunks keeps his own level of that save, not the party's highest.
        let trunks = slot.record(9).unwrap();
        assert_eq!((trunks.level(), trunks.unit_id()), (80, 105));
        assert_eq!((trunks.bp(), trunks.exp(), trunks.max_hp()), (1009, 2009, 300));
        let goku = slot.record(0).unwrap();
        assert_eq!((goku.level(), goku.bp(), goku.flags()), (99, 1000, 0), "in the roster");
        assert_eq!(wide_level_kept(&synthesized, 0), 110);
        let high = synthesized.high.as_ref().unwrap();
        assert_eq!((high[0], high[4]), (2, 1), "the party's high parts, by position");
        assert_eq!(high[SNAPSHOT_HIGH_AT], 3, "Goku's was in the snapshot, and stays there");
    }

    #[test]
    fn a_cast_member_of_a_chapters_save_is_floored_and_may_be_at_100() {
        let trunks_of = |level: u8| {
            let source = chapter_save(&[(0, &[(1, 1, 70, 0, 0), (9, 105, level, 0, 0)], &[])]);
            let chapter = after_trunks("level_floor = 60");
            let synthesized = synthesize(&CAPPED_999, &chapter, &source).unwrap();
            synthesized.save.slot(0).unwrap().record(9).unwrap()
        };
        let low = trunks_of(50);
        assert_eq!((low.level(), low.max_hp()), (60, 80 + 10 * 60), "his own table at the floor");
        let top = trunks_of(100);
        assert_eq!((top.level(), top.bp()), (100, 1009), "copied");
        // A record of slot 9 that is another unit's is not this cast's: it takes the party's highest.
        let source = chapter_save(&[(0, &[(1, 1, 70, 0, 0), (9, 9, 80, 0, 0)], &[])]);
        let synthesized = synthesize(&CAPPED_999, &after_trunks(""), &source).unwrap();
        assert_eq!(level_of(&synthesized, 9), 70);
    }

    #[test]
    fn a_chapters_save_gives_its_most_advanced_slot() {
        let early: &[Kept] = &[(1, 1, 61, 0, 0)];
        let late: &[Kept] = &[(1, 1, 99, 130, 0)];
        let source = chapter_save(&[(0, early, &[]), (2, late, &[])]);
        let Source::Chapter { sram, mods, .. } = &source else { panic!("a chapter's save") };
        assert_eq!(latest_slot(sram, mods.as_deref()), Some(2));
        let synthesized = synthesize(&CAPPED_999, &after_trunks(""), &source).unwrap();
        assert_eq!(wide_level_kept(&synthesized, 1), 130);
        // Without the sidecar both are bytes: 99 is still ahead of 61.
        assert_eq!(latest_slot(sram, None), Some(2));
        // Equal levels: the more EXP wins; a full tie, the first slot.
        let same = chapter_save(&[(1, early, &[]), (2, early, &[])]);
        let Source::Chapter { sram, mods, .. } = &same else { panic!("a chapter's save") };
        assert_eq!(latest_slot(sram, mods.as_deref()), Some(1));
    }

    #[test]
    fn a_chapters_save_without_a_game_is_refused() {
        for sram in [SaveFile::blank().as_bytes().to_vec(), vec![0; 3]] {
            assert_eq!(latest_slot(&sram, None), None);
            let source = Source::Chapter { sram, mods: None, bag: None };
            let why = synthesize(&CAPPED_999, &after_trunks(""), &source).unwrap_err().to_string();
            assert!(why.contains("the chapter's save holds no game"), "{why}");
        }
    }
}
