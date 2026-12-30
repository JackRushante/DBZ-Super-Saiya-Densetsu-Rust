//! The data tables of a pack (M10, Task 7): `tables.toml`, which holds the units with their names and command lists, the
//! attacks, the encounter groups, the characters' level rows and caps, and the new objects. A pack's `[[tables]]` entry names the file.
//! Each row is checked here and laid out as one slot of a data family (`Family::Unit` to `Family::LevelCap`), in the bytes
//! the game reads (`docs/re/data/units.md`, `characters.md`, `kaioken-bp.md` section 3). The redirectors of
//! `ssd-game::mods::tables` give the game those bytes at the addresses it reads them from.
//!
//! ```toml
//! [[unit]]                          # id 0 to 104 replaces the original unit, 105 to 254 is a new one
//! id = 105
//! name = "Guard"                    # plain text, at most 15 tiles
//! class = 1                         # 0 to 6
//! level = 5                         # 0 to 255
//! hp = 300                          # 0 to 65535
//! bp = 100000                       # 0 to 16777215
//! ki = 50                           # 0 to 65535
//! defence = 30                      # 0 to 255 (the defence factor of the record)
//! tie = 7                           # 0 to 255 (the tie-break byte of the record)
//! exp = 1234                        # the EXP reward, 0 to 16777215
//! sprite_like = 4                   # an original unit (0 to 104) whose battle sprite it uses: required for a new unit
//! absorbs_ki = true                 # a ki attack heals the unit by its damage, up to its maximum HP (default false)
//! absorb_bp_percent = 20            # with absorbs_ki: percent of its BP gained with each ki attack absorbed (default 0)
//! endless_ki = true                 # the unit's KI never runs out (default false)
//! regenerates = 8                   # percent of maximum HP gained at the end of every round (default 0)
//! drop = 44                         # an object (0 to 127) the unit may leave after a won battle
//! next_form = 106                   # in a battle the unit becomes this unit at its HP floor, instead of falling
//! form_at = 50                      # the floor, a percent of its maximum HP, 0 to 99 (default 0: at the end of its HP)
//! form_skippable = true             # a blow from above the floor to 0 beats it (default false)
//! form_line = 400                   # a message of the pack said before the change (default none)
//! drop_chance = 30                  # its chance in percent, 1 to 100 (default 100)
//! [[unit.command]]                  # the command list, slot 0 first: required for a new unit
//! id = 0                            # a command id, 0 to 255 (255 is the blank line)
//! attr = 16                         # 0 to 255
//! factor = 4                        # the attack factor, 0 to 255 (255 is none)
//!
//! [[attack]]                        # id 0 to 68 replaces the original attack, 69 to 254 is a new one
//! id = 69
//! name = "Guard Blow"
//! ki = 10                           # the KI cost, 0 to 255
//! animation_like = 0                # an original attack (0 to 64) whose effect and animation the attack uses
//! drain_hp = 50                     # percent of the damage the user gains as HP (default 0)
//! drain_ki = 30                     # KI taken from the target and given to the user (default 0)
//! stun = true                       # each fighter hit loses its next action (default false)
//!
//! [[group]]                         # id 0 to 111 replaces the original group, 112 to 254 is a new one
//! id = 112
//! units = [105, 105]                # 1 to 5 unit ids, the enemies of the group in order
//! normal_attacks = true             # the group's units use their plain attack only (default false)
//! loot = 60                         # percent chance of an object of the loot pool after the battle (default none)
//!
//! [[character]]                     # ids 0 to 11
//! id = 0
//! cap = 100                         # the level cap, 1 to 999 (past the 100 rows their law goes on)
//! [character.curve]                 # either the curve, or 100 rows: [[character.row]] (bp, exp, hp, ki, tie)
//! hp = { a = 80, b = 12, c = 1.0 }  # each value is a + b * level^c, rounded
//! ki = { a = 4, b = 0, c = 1.0 }
//! bp = { a = 0, b = 100, c = 1.2 }
//! exp = { a = -10, b = 10, c = 2.5 }
//! tie = 0
//! [[character.row_override]]        # with a curve only: a level whose values change
//! level = 48
//! hp = 900
//!
//! [[object]]                        # a new object (item), id 40 to 127
//! id = 40
//! name = "Senzu"                    # plain text, at most 15 tiles
//! attributes = 0xC8                 # the attribute byte of the item list (`menus.md`); bit 0 is the game's
//! price = 50                        # 0 to 254, bought and sold at this figure; left out: no price
//! help = ["Restores all HP"]        # 1 to 3 lines of at most 16 cells
//! portrait = "art/hd/senzu.png"     # the HD picture, 128 x 128, a file of the pack
//! effect_like = 0                   # an original object (0 to 32, but not 15) whose effect runs
//! # or, in its place, an effect of the engine's own: `effect = "defence"` with `amount = 20` (1 to 255), a battle object
//! # that asks for a member (`attributes = 0x88`)
//! exp_bonus = 50                    # a weighted object: percent more EXP for who carries it (1 to 255) ...
//! slow = 40                         # ... and percent less turn-order tie-break (1 to 100); either or both
//! wearer = 3                        # the character it weighs on (0 to 11); left out: every member
//! ```

use crate::Family;
use crate::text::{LineError, NAME_CELLS, Piece, line};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::fmt;

/// The original units: ids `0..=104` replace their rows, `105` and up are new.
pub const ORIGINAL_UNITS: i64 = 105;
/// The original attacks: ids `0..=68` replace theirs, `69` and up are new.
pub const ORIGINAL_ATTACKS: i64 = 69;
/// The original attacks that have an entry in the effect table `1D:8E3A` (65 bytes, `docs/re/data/kaioken-bp.md`):
/// the ones a pack's attack can borrow from (`animation_like`).
const EFFECT_ENTRIES: i64 = 65;
/// The original encounter groups: ids `0..=111` replace theirs, `112` and up are new.
pub const ORIGINAL_GROUPS: i64 = 112;
/// The levels a character has rows for: 1 to 100.
pub const LEVELS: usize = 100;
/// The original objects: ids `0..=39`. A pack's `[[object]]` rows are new ones.
pub const ORIGINAL_OBJECTS: i64 = 40;
/// The highest id of a new object: the game doubles an object's id in 8 bits to find the name a message writes (`01:D0F4`).
pub const MAX_OBJECT: i64 = 127;
/// The last original object that has an effect (`item_effect_table`, 33 words): the models of `effect_like`.
const MAX_EFFECT: i64 = 32;
/// The original object whose steps a defence object takes: the battle power boost of one member. Its first step, which
/// applies the boost, is replaced by the raise of the defence factor.
const DEFENCE_MODEL: u8 = 5;
/// The attribute bits a defence object has: usable in a battle, and asks for a member.
const DEFENCE_ATTRIBUTES: i64 = 0x88;
/// The attribute bit of an object that cannot be dropped.
const KEPT_ATTRIBUTE: i64 = 0x04;
/// Porunga, the one original object that no row may take as its model: its effect keeps the wishes it has left in the
/// state word of its entry of the item list (`item_extra`), which an entry of a new object does not get.
const PORUNGA: i64 = 15;
/// The price byte of an object without a price.
pub const NO_PRICE: u8 = 0xFF;
/// The most lines of an object's help, and the most cells of a line: the longest of the game's own.
pub const HELP_LINES: usize = 3;
pub const HELP_CELLS: usize = 16;
/// The offsets in an object's item ([`Family::Object`]), after its attribute byte: the price, the model, the amount of
/// its defence effect (0: none) and the name.
pub const OBJECT_PRICE_AT: u32 = 1;
pub const OBJECT_LIKE_AT: u32 = 2;
pub const OBJECT_DEFENCE_AT: u32 = 3;
pub const OBJECT_NAME_AT: u32 = 4;
/// The sprite byte of a unit that borrows no sprite.
pub const NO_SPRITE: u8 = 0xFF;
/// The length of a unit's item: its 14-byte row, then the sprite byte.
pub const UNIT_ITEM_LEN: usize = 15;
/// The offset of a unit's sprite byte in its item.
pub const UNIT_SPRITE_AT: u32 = 14;
/// The offset of an attack's name in its item: its KI cost and its animation byte come first.
pub const ATTACK_NAME_AT: u32 = 2;
/// The bit of a unit's rules ([`Family::UnitRules`]) for `absorbs_ki`.
pub const UNIT_ABSORBS_KI: u8 = 0x01;
/// The bit of a unit's rules for `endless_ki`.
pub const UNIT_ENDLESS_KI: u8 = 0x02;
/// The bit of a unit's rules that says the item has its fourth byte, the percent of `regenerates`.
pub const UNIT_REGENERATES: u8 = 0x04;
/// The offset of that byte in the item.
pub const UNIT_REGENERATES_AT: u32 = 3;
/// The bit of a unit's rules that says the item has its fifth byte, the percent of `absorb_bp_percent`. The fourth is
/// there too: 0, without its bit, for a unit that does not regenerate.
pub const UNIT_ABSORBS_BP: u8 = 0x08;
/// The offset of that byte in the item.
pub const UNIT_ABSORBS_BP_AT: u32 = 4;
/// The offset of a charged move's message (2 bytes) in its rules, which only such a move has.
pub const ATTACK_MESSAGE_AT: u32 = 5;

/// The flags of an attack's rules ([`Family::AttackRules`]): `stun`, `charge` and `first`.
pub const ATTACK_STUN: u8 = 0x01;
pub const ATTACK_CHARGE: u8 = 0x02;
pub const ATTACK_FIRST: u8 = 0x04;
/// The flag of a move with `announce`: its message is at [`ATTACK_ANNOUNCE_AT`].
pub const ATTACK_ANNOUNCE: u8 = 0x08;
/// The offset of that message (2 bytes), after the charge's two (0 for a move without a charge).
pub const ATTACK_ANNOUNCE_AT: u32 = 7;
/// The offsets of an attack rules item's drain of HP (percent), drain of KI and HP cost (percent).
pub const ATTACK_DRAIN_HP_AT: u32 = 1;
pub const ATTACK_DRAIN_KI_AT: u32 = 2;
pub const ATTACK_HP_COST_AT: u32 = 3;
/// The offsets of a unit's next form ([`Family::UnitForm`]): the unit it becomes, the floor in percent, the flags and the
/// message of its line (16 bits).
pub const FORM_NEXT_AT: u32 = 0;
pub const FORM_AT_AT: u32 = 1;
pub const FORM_FLAGS_AT: u32 = 2;
pub const FORM_LINE_AT: u32 = 3;
/// The length of a [`Family::UnitForm`] item.
pub const FORM_ITEM_LEN: usize = 5;
/// The flags of a unit's next form: a blow from above the floor to 0 beats the unit (`form_skippable`); the item names a line.
pub const FORM_SKIPPABLE: u8 = 0x01;
pub const FORM_LINE: u8 = 0x02;
/// The highest floor of `form_at`, a percent of the maximum HP.
pub const MAX_FORM_AT: i64 = 99;
/// The first message number a pack adds (the original's messages are 0 to 367), and the highest one.
const FIRST_PACK_MESSAGE: i64 = 368;
const MAX_MESSAGE: i64 = 16_383;
/// The original units that withdraw at an HP floor of their own (`docs/re/data/battle.md`, "Enemy scaling"): Zarbon's first form
/// and Frieza's first three. They keep the story's road and take no `next_form`.
const WITHDRAWING_UNITS: [i64; 4] = [30, 53, 54, 55];
/// The bit of a group's rules ([`Family::GroupRules`]) for `normal_attacks`.
pub const GROUP_NORMAL_ATTACKS: u8 = 0x01;
/// The byte of a group's rules after the flags: the percent chance that a won battle of the group leaves an object of the
/// loot pool ([`crate::loot`]); 0 for none.
pub const GROUP_LOOT_AT: u32 = 1;
/// The byte of a unit's rules ([`Family::UnitRules`]) after the flags: the object the unit drops, `NO_DROP` for none; then the
/// chance of the drop, a percent.
pub const UNIT_DROP_AT: u32 = 1;
pub const UNIT_DROP_CHANCE_AT: u32 = 2;
/// The drop byte of a unit that drops nothing.
pub const NO_DROP: u8 = 0xFF;
/// The weighted numbers every object carries after its name ([`Family::Object`]): the EXP bonus and the slowing, both percents
/// (0: none), and the character who wears it ([`NO_WEARER`]: every member).
pub const OBJECT_WEIGHT_LEN: usize = 3;
/// The wearer byte of an object that weighs on the whole party.
pub const NO_WEARER: u8 = 0xFF;
/// The length of a character's level row.
pub const LEVEL_ROW_LEN: usize = 11;
/// The highest id of a unit, an attack or a group: `$FF` is the empty slot of a group.
const MAX_ID: i64 = 254;
/// The highest character id the tables give rows to.
const MAX_CHARACTER: i64 = 11;
/// The highest class of a unit (`units.md`, byte 0).
const MAX_CLASS: i64 = 6;
/// The largest 24-bit value (BP, EXP).
const MAX24: i64 = 0xFF_FFFF;
/// The largest 16-bit value (HP, KI).
const MAX16: i64 = 0xFFFF;
/// The largest byte.
const MAX8: i64 = 0xFF;

/// One slot a row of the tables fills: its family, its id, and the bytes the game reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compiled {
    /// The family the slot is in (`Family::Unit` to `Family::LevelCap`).
    pub family: Family,
    /// The slot's id within its family.
    pub id: u16,
    /// The bytes of the slot, in the layout the game reads.
    pub bytes: Vec<u8>,
}

/// Why a tables file is refused. Each names the table and its id, and the field or the rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TablesError {
    /// The file is not TOML of the tables form (an unknown key, a value of the wrong type). The parser's message gives
    /// the position.
    Parse(String),
    /// A value outside its range: `what` names the table, its id and the field.
    Range { what: String, value: i64, min: i64, max: i64 },
    /// A row that is not right as a whole: a missing part, a duplicate id, a name that does not encode, a curve that
    /// gives a value outside its field.
    Row(String),
}

impl fmt::Display for TablesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(message) => write!(f, "the tables file is not valid: {message}"),
            Self::Range { what, value, min, max } => {
                write!(f, "{what} is {value}, it must be {min} to {max}")
            }
            Self::Row(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for TablesError {}

/// The whole of a `tables.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    unit: Vec<UnitDef>,
    #[serde(default)]
    attack: Vec<AttackDef>,
    #[serde(default)]
    group: Vec<GroupDef>,
    #[serde(default)]
    character: Vec<CharacterDef>,
    #[serde(default)]
    object: Vec<ObjectDef>,
    #[serde(default)]
    form: Vec<crate::forms::FormDef>,
}

/// A `[[object]]`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ObjectDef {
    id: i64,
    name: String,
    attributes: i64,
    #[serde(default)]
    price: Option<i64>,
    help: Vec<String>,
    portrait: String,
    #[serde(default)]
    effect_like: Option<i64>,
    #[serde(default)]
    effect: Option<String>,
    #[serde(default)]
    amount: Option<i64>,
    #[serde(default)]
    exp_bonus: Option<i64>,
    #[serde(default)]
    slow: Option<i64>,
    #[serde(default)]
    wearer: Option<i64>,
}

/// A checked `[[object]]` row, in the words of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectRow {
    pub id: u8,
    pub name: String,
    /// The attribute byte of the object's entry in the item list.
    pub attributes: u8,
    /// The price, `None` for an object without one.
    pub price: Option<u8>,
    pub help: Vec<String>,
    /// The HD picture, a file of the pack.
    pub portrait: String,
    /// The original object whose effect runs; for a defence object, the one whose steps it takes.
    pub effect_like: u8,
    /// For `effect = "defence"`, what a use adds to the member's defence factor.
    pub defence: Option<u8>,
    /// The percent of EXP a battle gives more to the member who carries the object.
    pub exp_bonus: Option<u8>,
    /// The percent the carrier's tie-break byte (the turn order's) is lowered by.
    pub slow: Option<u8>,
    /// The character the weight is for; `None`: every member.
    pub wearer: Option<u8>,
}

/// A `[[unit]]`. Its stats and name are all given, or (for an original unit only) `commands_only = true` gives its command list
/// alone, and the original's stats, name and sprite stay.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UnitDef {
    id: i64,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    class: Option<i64>,
    #[serde(default)]
    level: Option<i64>,
    #[serde(default)]
    hp: Option<i64>,
    #[serde(default)]
    bp: Option<i64>,
    #[serde(default)]
    ki: Option<i64>,
    #[serde(default)]
    defence: Option<i64>,
    #[serde(default)]
    tie: Option<i64>,
    #[serde(default)]
    exp: Option<i64>,
    #[serde(default)]
    sprite_like: Option<i64>,
    #[serde(default)]
    absorbs_ki: bool,
    #[serde(default)]
    absorb_bp_percent: Option<i64>,
    #[serde(default)]
    endless_ki: bool,
    #[serde(default)]
    regenerates: Option<i64>,
    #[serde(default)]
    drop: Option<i64>,
    #[serde(default)]
    drop_chance: Option<i64>,
    #[serde(default)]
    next_form: Option<i64>,
    #[serde(default)]
    form_at: Option<i64>,
    #[serde(default)]
    form_skippable: bool,
    #[serde(default)]
    form_line: Option<i64>,
    #[serde(default)]
    commands_only: bool,
    #[serde(default)]
    commands_append: bool,
    /// Command ids taken out of the original unit's list, before the appended slots.
    #[serde(default)]
    commands_drop: Vec<i64>,
    #[serde(default)]
    command: Vec<CommandDef>,
}

/// A `[[unit.command]]`: one slot of the command list.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CommandDef {
    id: i64,
    attr: i64,
    factor: i64,
}

/// A `[[attack]]`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AttackDef {
    id: i64,
    name: String,
    ki: i64,
    animation_like: i64,
    #[serde(default)]
    drain_hp: i64,
    #[serde(default)]
    drain_ki: i64,
    #[serde(default)]
    stun: bool,
    #[serde(default)]
    hp_cost: i64,
    #[serde(default)]
    charge: bool,
    #[serde(default)]
    first: bool,
    charge_message: Option<i64>,
    announce: Option<i64>,
}

/// A `[[group]]`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupDef {
    id: i64,
    units: Vec<i64>,
    #[serde(default)]
    normal_attacks: bool,
    loot: Option<i64>,
}

/// A `[[character]]`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CharacterDef {
    id: i64,
    cap: i64,
    #[serde(default)]
    row: Vec<RowDef>,
    #[serde(default)]
    curve: Option<CurveDef>,
    #[serde(default)]
    row_override: Vec<OverrideDef>,
}

/// A `[[character.row]]`: one level's row, in the fields of `characters.md`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RowDef {
    bp: i64,
    exp: i64,
    hp: i64,
    ki: i64,
    tie: i64,
}

/// A `[character.curve]`: four formulas and the tie-break byte the rows of the curve share.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CurveDef {
    hp: Formula,
    ki: Formula,
    bp: Formula,
    exp: Formula,
    #[serde(default)]
    tie: i64,
}

/// A formula `a + b * level^c`.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Formula {
    a: f64,
    b: f64,
    c: f64,
}

/// A `[[character.row_override]]`: the fields it names change for its level, the others keep the curve's value.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OverrideDef {
    level: i64,
    #[serde(default)]
    bp: Option<i64>,
    #[serde(default)]
    exp: Option<i64>,
    #[serde(default)]
    hp: Option<i64>,
    #[serde(default)]
    ki: Option<i64>,
    #[serde(default)]
    tie: Option<i64>,
}

/// A unit's stats row as the game reads it: the 14 bytes of `units.md`, then the sprite byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct UnitRow {
    class: u8,
    level: u8,
    hp: u16,
    bp: u32,
    ki: u16,
    defence: u8,
    tie: u8,
    exp: u32,
    sprite: u8,
}

impl UnitRow {
    /// The 15 bytes: class, level, HP (low first), BP (24 bits, low first), KI, defence, tie, EXP (24 bits), sprite.
    fn bytes(self) -> [u8; 15] {
        let [hp0, hp1] = self.hp.to_le_bytes();
        let [bp0, bp1, bp2, _] = self.bp.to_le_bytes();
        let [ki0, ki1] = self.ki.to_le_bytes();
        let [exp0, exp1, exp2, _] = self.exp.to_le_bytes();
        [
            self.class,
            self.level,
            hp0,
            hp1,
            bp0,
            bp1,
            bp2,
            ki0,
            ki1,
            self.defence,
            self.tie,
            exp0,
            exp1,
            exp2,
            self.sprite,
        ]
    }
}

/// A character's row for one level, in the 11 bytes of `characters.md`: the BP and the KI the level gives, the EXP it begins
/// at, its maximum HP and the record's byte `$0E`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelRow {
    pub bp: u32,
    pub exp: u32,
    pub hp: u16,
    pub ki: u16,
    pub tie: u8,
}

impl LevelRow {
    /// The 11 bytes: BP (24 bits, low first), EXP (24 bits), HP, KI, tie.
    fn bytes(self) -> [u8; 11] {
        let [bp0, bp1, bp2, _] = self.bp.to_le_bytes();
        let [exp0, exp1, exp2, _] = self.exp.to_le_bytes();
        let [hp0, hp1] = self.hp.to_le_bytes();
        let [ki0, ki1] = self.ki.to_le_bytes();
        [bp0, bp1, bp2, exp0, exp1, exp2, hp0, hp1, ki0, ki1, self.tie]
    }
}

/// The slots of the tables file `text`, checked and laid out. Every row is refused with its table, its id and the field
/// that is wrong.
///
/// # Errors
///
/// [`TablesError::Parse`] for a file that is not the tables form, [`TablesError::Range`] for a value out of its range,
/// [`TablesError::Row`] for a row that is not right as a whole.
pub fn compile(text: &str) -> Result<Vec<Compiled>, TablesError> {
    let file: File = toml::from_str(text).map_err(|error| TablesError::Parse(error.to_string()))?;
    let mut items = Vec::new();
    items.extend(each("unit", &file.unit, |def| def.id, unit)?);
    forms_chain(&file.unit)?;
    items.extend(each("attack", &file.attack, |def| def.id, attack)?);
    items.extend(each("group", &file.group, |def| def.id, group)?);
    items.extend(each("character", &file.character, |def| def.id, character)?);
    items.extend(each("object", &file.object, |def| def.id, object)?);
    items.extend(each("form", &file.form, |def| def.id, crate::forms::row)?);
    Ok(items)
}

/// The `[[object]]` rows of the tables file `text`, checked as [`compile`] checks the whole file.
///
/// # Errors
///
/// As [`compile`].
pub fn objects(text: &str) -> Result<Vec<ObjectRow>, TablesError> {
    compile(text)?;
    let file: File = toml::from_str(text).map_err(|error| TablesError::Parse(error.to_string()))?;
    file.object
        .into_iter()
        .map(|def| {
            let (effect_like, defence) = effect(&format!("object {}", def.id), &def)?;
            Ok(ObjectRow {
                id: def.id as u8,
                name: def.name,
                attributes: def.attributes as u8,
                price: def.price.map(|price| price as u8),
                help: def.help,
                portrait: def.portrait,
                effect_like,
                defence,
                exp_bonus: def.exp_bonus.map(|bonus| bonus as u8),
                slow: def.slow.map(|slow| slow as u8),
                wearer: def.wearer.map(|wearer| wearer as u8),
            })
        })
        .collect()
}

/// The effect of an `[[object]]`: its model, and the amount of a defence effect. A row has `effect_like` or `effect`.
fn effect(what: &str, def: &ObjectDef) -> Result<(u8, Option<u8>), TablesError> {
    let refused = |rule: &str| Err(TablesError::Row(format!("{what}: {rule}")));
    match (def.effect_like, def.effect.as_deref()) {
        (Some(_), Some(_)) => refused("it has `effect_like` or `effect`, not both"),
        (None, None) => refused("it needs `effect_like` or `effect`"),
        (Some(_), None) if def.amount.is_some() => refused("`amount` goes with `effect`"),
        (Some(PORUNGA), None) => refused(
            "effect_like 15 is refused: Porunga keeps the wishes it has left with its entry of the item list \
             (`item_extra`), and the entry of a new object does not get them",
        ),
        (Some(like), None) => {
            let like = bounded(format!("{what}: effect_like"), like, 0, MAX_EFFECT)?;
            Ok((like as u8, None))
        }
        (None, Some("defence")) => {
            let Some(amount) = def.amount else {
                return refused("the effect `defence` needs its `amount`");
            };
            let amount = bounded(format!("{what}: amount"), amount, 1, MAX8)?;
            if def.attributes & !KEPT_ATTRIBUTE != DEFENCE_ATTRIBUTES {
                return refused(
                    "the effect `defence` has the attributes 0x88 (or 0x8C): used in a battle, on a party member. Not \
                     on the map: the next battle's start gives every member its unit's factor again",
                );
            }
            Ok((DEFENCE_MODEL, Some(amount as u8)))
        }
        (None, Some(other)) => {
            refused(&format!("`{other}` is not an effect: the engine's own is `defence`"))
        }
    }
}

/// The weighted numbers of an `[[object]]` ([`OBJECT_WEIGHT_LEN`] bytes), zeros for an object that weighs nothing.
fn weight(what: &str, def: &ObjectDef) -> Result<Vec<u8>, TablesError> {
    if def.exp_bonus.is_none() && def.slow.is_none() {
        if def.wearer.is_some() {
            return Err(TablesError::Row(format!(
                "{what}: `wearer` goes with `exp_bonus` or `slow`"
            )));
        }
        return Ok(vec![0, 0, NO_WEARER]);
    }
    let bonus = match def.exp_bonus {
        Some(bonus) => bounded(format!("{what}: exp_bonus"), bonus, 1, MAX8)? as u8,
        None => 0,
    };
    let slow = match def.slow {
        Some(slow) => bounded(format!("{what}: slow"), slow, 1, 100)? as u8,
        None => 0,
    };
    let wearer = match def.wearer {
        Some(wearer) => bounded(format!("{what}: wearer"), wearer, 0, MAX_CHARACTER)? as u8,
        None => NO_WEARER,
    };
    Ok(vec![bonus, slow, wearer])
}

/// An `[[object]]`: its attribute byte, price, model, defence amount, name and weighted numbers ([`Family::Object`]), its help as the game reads a string of
/// the item help (each line ended by `$FF`, the page by one more), and the path of its picture, which the image build
/// replaces by the art it derives.
fn object(def: &ObjectDef) -> Result<Vec<Compiled>, TablesError> {
    let id = bounded("object id".to_owned(), def.id, ORIGINAL_OBJECTS, MAX_OBJECT)? as u16;
    let what = format!("object {id}");
    let attributes = bounded(format!("{what}: attributes"), def.attributes, 0, MAX8)? as u8;
    if attributes & 1 != 0 {
        return Err(TablesError::Row(format!(
            "{what}: bit 0 of the attributes is the game's (it sets it while the object cannot be used)"
        )));
    }
    let price = match def.price {
        Some(price) => bounded(format!("{what}: price"), price, 0, i64::from(NO_PRICE) - 1)? as u8,
        None => NO_PRICE,
    };
    let (like, defence) = effect(&what, def)?;
    let mut bytes = vec![attributes, price, like, defence.unwrap_or(0)];
    bytes.extend(name_bytes(&what, &def.name)?);
    bytes.extend(weight(&what, def)?);
    if !(1..=HELP_LINES).contains(&def.help.len()) {
        return Err(TablesError::Row(format!(
            "{what}: the help is 1 to {HELP_LINES} lines, the file has {}",
            def.help.len()
        )));
    }
    let mut help = Vec::new();
    for line in &def.help {
        let tiles = tiles_of(&format!("{what}: the help line"), line)?;
        if tiles.is_empty() || tiles.len() > HELP_CELLS {
            return Err(TablesError::Row(format!(
                "{what}: the help line `{line}` is {} cells, a line is 1 to {HELP_CELLS} cells",
                tiles.len()
            )));
        }
        help.extend(tiles);
        help.push(0xFF);
    }
    help.push(0xFF);
    Ok(vec![
        Compiled { family: Family::Object, id, bytes },
        Compiled { family: Family::ObjectHelp, id, bytes: help },
        Compiled { family: Family::ObjectPortrait, id, bytes: def.portrait.clone().into_bytes() },
    ])
}

/// Each row of `defs`, in order, with its slots; an id given twice is refused.
fn each<T>(
    table: &str,
    defs: &[T],
    id: impl Fn(&T) -> i64,
    row: impl Fn(&T) -> Result<Vec<Compiled>, TablesError>,
) -> Result<Vec<Compiled>, TablesError> {
    let mut seen = BTreeSet::new();
    let mut items = Vec::new();
    for def in defs {
        if !seen.insert(id(def)) {
            return Err(TablesError::Row(format!("{table} {} is given twice", id(def))));
        }
        items.extend(row(def)?);
    }
    Ok(items)
}

/// The value `value` if it is within `min` to `max`, else the refusal that names `what`.
fn bounded(what: String, value: i64, min: i64, max: i64) -> Result<i64, TablesError> {
    if (min..=max).contains(&value) {
        Ok(value)
    } else {
        Err(TablesError::Range { what, value, min, max })
    }
}

/// A `[[unit]]`: its stats row and name, and its command list if it has one. A new unit needs a sprite and a command list.
/// With `commands_only` it is [`commands_only`].
fn unit(def: &UnitDef) -> Result<Vec<Compiled>, TablesError> {
    let id = bounded("unit id".to_owned(), def.id, 0, MAX_ID)?;
    if def.commands_only && def.commands_append {
        return Err(TablesError::Row(format!(
            "unit {id}: `commands_only` and `commands_append` cannot both be given"
        )));
    }
    if !def.commands_drop.is_empty() && (!def.commands_append || id >= ORIGINAL_UNITS) {
        return Err(TablesError::Row(format!(
            "unit {id}: `commands_drop` goes with `commands_append = true` on an original unit (0 to {})",
            ORIGINAL_UNITS - 1
        )));
    }
    if def.commands_only || def.commands_append {
        return unit_commands_only(id, def);
    }
    let what = |field: &str| format!("unit {id}: {field}");
    let given = |field: &str, value: Option<i64>| {
        value.ok_or_else(|| {
            TablesError::Row(format!(
                "unit {id}: its {field} is missing (a unit gives all its stats and its name, or says `commands_only = true` to replace its command list alone)"
            ))
        })
    };
    let class = bounded(what("class"), given("class", def.class)?, 0, MAX_CLASS)?;
    let level = bounded(what("level"), given("level", def.level)?, 0, MAX8)?;
    let hp = bounded(what("hp"), given("hp", def.hp)?, 0, MAX16)?;
    let bp = bounded(what("bp"), given("bp", def.bp)?, 0, MAX24)?;
    let ki = bounded(what("ki"), given("ki", def.ki)?, 0, MAX16)?;
    let defence = bounded(what("defence"), given("defence", def.defence)?, 0, MAX8)?;
    let tie = bounded(what("tie"), given("tie", def.tie)?, 0, MAX8)?;
    let exp = bounded(what("exp"), given("exp", def.exp)?, 0, MAX24)?;
    let name = def.name.as_deref().ok_or_else(|| {
        TablesError::Row(format!(
            "unit {id}: its name is missing (a unit gives all its stats and its name, or says `commands_only = true`)"
        ))
    })?;
    let new = id >= ORIGINAL_UNITS;
    let sprite = match def.sprite_like {
        Some(sprite) => bounded(what("sprite_like"), sprite, 0, ORIGINAL_UNITS - 1)? as u8,
        None if new => {
            return Err(TablesError::Row(format!(
                "unit {id} is a new unit: it names the original unit whose sprite it uses (`sprite_like`, 0 to 104)"
            )));
        }
        None => NO_SPRITE,
    };
    let commands = commands(&format!("unit {id}"), &def.command)?;
    if new && commands.is_empty() {
        return Err(TablesError::Row(format!(
            "unit {id} is a new unit: it needs its command list (`[[unit.command]]`)"
        )));
    }
    let row = UnitRow {
        class: class as u8,
        level: level as u8,
        hp: hp as u16,
        bp: bp as u32,
        ki: ki as u16,
        defence: defence as u8,
        tie: tie as u8,
        exp: exp as u32,
        sprite,
    };
    let id = id as u16;
    let mut items = vec![
        Compiled { family: Family::Unit, id, bytes: row.bytes().to_vec() },
        Compiled { family: Family::UnitName, id, bytes: name_bytes(&format!("unit {id}"), name)? },
    ];
    if !commands.is_empty() {
        items.push(Compiled { family: Family::CommandList, id, bytes: command_list(&commands) });
    }
    let rules = [(def.absorbs_ki, UNIT_ABSORBS_KI), (def.endless_ki, UNIT_ENDLESS_KI)]
        .into_iter()
        .filter_map(|(on, bit)| on.then_some(bit))
        .fold(0, |rules, bit| rules | bit);
    let drop = drop(&format!("unit {id}"), def)?;
    let regenerates = def.regenerates.unwrap_or(0);
    let regenerates = bounded(format!("unit {id}: regenerates"), regenerates, 0, 100)? as u8;
    let rules = if regenerates == 0 { rules } else { rules | UNIT_REGENERATES };
    let absorbs_bp = absorbs_bp(&format!("unit {id}"), def)?;
    let rules = if absorbs_bp == 0 { rules } else { rules | UNIT_ABSORBS_BP };
    if rules != 0 || drop.is_some() {
        let (object, chance) = drop.unwrap_or((NO_DROP, 0));
        let mut bytes = vec![rules, object, chance];
        if regenerates != 0 || absorbs_bp != 0 {
            bytes.push(regenerates);
        }
        if absorbs_bp != 0 {
            bytes.push(absorbs_bp);
        }
        items.push(Compiled { family: Family::UnitRules, id, bytes });
    }
    if let Some(form) = next_form(id, def)? {
        items.push(form);
    }
    Ok(items)
}

/// The percent of its BP a `[[unit]]` gains with each ki attack it absorbs, 0 for none.
fn absorbs_bp(what: &str, def: &UnitDef) -> Result<u8, TablesError> {
    let Some(percent) = def.absorb_bp_percent else { return Ok(0) };
    if !def.absorbs_ki {
        return Err(TablesError::Row(format!(
            "{what}: `absorb_bp_percent` goes with `absorbs_ki`"
        )));
    }
    Ok(bounded(format!("{what}: absorb_bp_percent"), percent, 0, 100)? as u8)
}

/// The next form of a `[[unit]]` that gives all its stats ([`Family::UnitForm`]): `next_form`, `form_at`, `form_skippable` and
/// `form_line`. The last three go with `next_form`.
fn next_form(id: u16, def: &UnitDef) -> Result<Option<Compiled>, TablesError> {
    let what = format!("unit {id}");
    let Some(next) = def.next_form else {
        let given = [
            ("form_at", def.form_at.is_some()),
            ("form_skippable", def.form_skippable),
            ("form_line", def.form_line.is_some()),
        ];
        if let Some((field, _)) = given.iter().find(|(_, given)| *given) {
            return Err(TablesError::Row(format!("{what}: `{field}` goes with `next_form`")));
        }
        return Ok(None);
    };
    if WITHDRAWING_UNITS.contains(&i64::from(id)) {
        return Err(TablesError::Row(format!(
            "{what} withdraws at an HP floor of its own in the original's story fights: it takes no `next_form` (give a new unit with its `sprite_like` instead)"
        )));
    }
    let next = bounded(format!("{what}: next_form"), next, 0, MAX_ID)?;
    if next == i64::from(id) {
        return Err(TablesError::Row(format!("{what}: its `next_form` is itself")));
    }
    let at = bounded(format!("{what}: form_at"), def.form_at.unwrap_or(0), 0, MAX_FORM_AT)?;
    let line = match def.form_line {
        Some(line) => bounded(format!("{what}: form_line"), line, FIRST_PACK_MESSAGE, MAX_MESSAGE)?,
        None => 0,
    };
    let mut flags = 0;
    if def.form_skippable {
        flags |= FORM_SKIPPABLE;
    }
    if def.form_line.is_some() {
        flags |= FORM_LINE;
    }
    let [low, high] = (line as u16).to_le_bytes();
    Ok(Some(Compiled {
        family: Family::UnitForm,
        id,
        bytes: vec![next as u8, at as u8, flags, low, high],
    }))
}

/// The next forms of a tables file as a whole: a next form is an original unit (0 to 104) or a unit of the same file, and
/// no chain of next forms comes back to a unit it has passed (the unit would never fall).
fn forms_chain(units: &[UnitDef]) -> Result<(), TablesError> {
    let defined: BTreeSet<i64> = units.iter().map(|def| def.id).collect();
    let next = |id: i64| units.iter().find(|def| def.id == id).and_then(|def| def.next_form);
    for def in units {
        let Some(first) = def.next_form else { continue };
        if first >= ORIGINAL_UNITS && !defined.contains(&first) {
            return Err(TablesError::Row(format!(
                "unit {}: its `next_form` {first} is not a unit: an original unit (0 to {}) or a `[[unit]]` of this file",
                def.id,
                ORIGINAL_UNITS - 1
            )));
        }
        let mut seen = vec![def.id];
        let mut at = Some(first);
        while let Some(unit) = at {
            if seen.contains(&unit) {
                let chain: Vec<String> =
                    seen.iter().chain([&unit]).map(ToString::to_string).collect();
                return Err(TablesError::Row(format!(
                    "unit {}: its next forms come back to unit {unit} ({}): such a unit would never fall",
                    def.id,
                    chain.join(" -> ")
                )));
            }
            seen.push(unit);
            at = next(unit);
        }
    }
    Ok(())
}

/// The drop of a `[[unit]]`: the object (0 to 127) and the chance in percent (1 to 100, 100 when left out).
fn drop(what: &str, def: &UnitDef) -> Result<Option<(u8, u8)>, TablesError> {
    let Some(object) = def.drop else {
        if def.drop_chance.is_some() {
            return Err(TablesError::Row(format!("{what}: `drop_chance` goes with `drop`")));
        }
        return Ok(None);
    };
    let object = bounded(format!("{what}: drop"), object, 0, MAX_OBJECT)? as u8;
    let chance = bounded(format!("{what}: drop_chance"), def.drop_chance.unwrap_or(100), 1, 100)?;
    Ok(Some((object, chance as u8)))
}

/// A `[[unit]]` with `commands_only = true`: the command list of an original unit (0 to 104), and nothing else. Its stats, name
/// and sprite are the original's, so it names none of them; a new unit has no original list to replace and is refused.
fn unit_commands_only(id: i64, def: &UnitDef) -> Result<Vec<Compiled>, TablesError> {
    let what = format!("unit {id}");
    // `commands_append` may name a new unit too: the image adds to the list an earlier file of the pack gave it.
    if id >= ORIGINAL_UNITS && !def.commands_append {
        return Err(TablesError::Row(format!(
            "{what} is a new unit: `commands_only` replaces the command list of an original unit (0 to {})",
            ORIGINAL_UNITS - 1
        )));
    }
    let given: Vec<&str> = [
        ("name", def.name.is_some()),
        ("class", def.class.is_some()),
        ("level", def.level.is_some()),
        ("hp", def.hp.is_some()),
        ("bp", def.bp.is_some()),
        ("ki", def.ki.is_some()),
        ("defence", def.defence.is_some()),
        ("tie", def.tie.is_some()),
        ("exp", def.exp.is_some()),
        ("sprite_like", def.sprite_like.is_some()),
        ("absorbs_ki", def.absorbs_ki),
        ("absorb_bp_percent", def.absorb_bp_percent.is_some()),
        ("endless_ki", def.endless_ki),
        ("regenerates", def.regenerates.is_some()),
        ("drop", def.drop.is_some()),
        ("drop_chance", def.drop_chance.is_some()),
        ("next_form", def.next_form.is_some()),
        ("form_at", def.form_at.is_some()),
        ("form_skippable", def.form_skippable),
        ("form_line", def.form_line.is_some()),
    ]
    .into_iter()
    .filter_map(|(field, is_given)| is_given.then_some(field))
    .collect();
    if !given.is_empty() {
        return Err(TablesError::Row(format!(
            "{what}: `commands_only` keeps the original's stats, name and sprite, so `{}` is not allowed",
            given.join("`, `")
        )));
    }
    let commands = commands(&what, &def.command)?;
    if commands.is_empty() && def.commands_drop.is_empty() {
        return Err(TablesError::Row(format!(
            "{what}: `commands_only` needs its command list (`[[unit.command]]`)"
        )));
    }
    // `commands_append` adds the slots after the original's: the image build joins them to the list it reads from the ROM.
    let family = if def.commands_append { Family::CommandAppend } else { Family::CommandList };
    let mut bytes = command_list(&commands);
    // After the list, which its readers measure by its count: the ids to take out of the original's.
    for &dropped in &def.commands_drop {
        bytes.push(bounded(format!("{what}: commands_drop"), dropped, 0, 255)? as u8);
    }
    Ok(vec![Compiled { family, id: id as u16, bytes }])
}

/// The commands of a list in the layout of [`command_list`], as `(id, attr, factor)`; `None` when the bytes are not such a list.
#[must_use]
pub fn command_list_commands(bytes: &[u8]) -> Option<Vec<[u8; 3]>> {
    let count = usize::from(*bytes.first()?);
    if bytes.len() < 1 + 4 * count {
        return None;
    }
    Some(
        (0..count)
            .map(|slot| [bytes[1 + slot], bytes[1 + count + slot], bytes[1 + 2 * count + 2 * slot]])
            .collect(),
    )
}

/// The original command list of unit `id` in `rom` (1 MiB `LoROM`): the word at `02:B7D2 + 2 * id` points at the list in
/// bank 2 (`kaioken-bp.md`, section 3). `None` for a unit past the table or a list that runs out of the ROM.
#[must_use]
pub fn original_command_list(rom: &[u8], id: u16) -> Option<Vec<[u8; 3]>> {
    let offset = |bank: usize, address: usize| {
        Some(bank * 0x8000 + address.checked_sub(0x8000)?.min(0x7FFF))
    };
    let table = offset(2, 0xB7D2)? + 2 * usize::from(id);
    let pointer = usize::from(u16::from_le_bytes([*rom.get(table)?, *rom.get(table + 1)?]));
    let start = offset(2, pointer)?;
    let count = usize::from(*rom.get(start)?);
    command_list_commands(rom.get(start..start + 1 + 4 * count)?)
}

/// The list of `commands` joined after the original list of unit `id`, in the layout the game reads.
#[must_use]
pub fn appended_command_list(rom: &[u8], id: u16, appended: &[u8]) -> Option<Vec<u8>> {
    let dropped = appended.get(1 + 4 * usize::from(*appended.first()?)..)?;
    let mut original = original_command_list(rom, id)?;
    original.retain(|command| !dropped.contains(&command[0]));
    joined_command_list(original, appended)
}

/// `commands` with the slots of the list `appended` after them; `None` when the joined list is too long.
#[must_use]
pub fn joined_command_list(mut commands: Vec<[u8; 3]>, appended: &[u8]) -> Option<Vec<u8>> {
    commands.extend(command_list_commands(appended)?);
    (commands.len() <= 255).then(|| command_list(&commands))
}

/// The command list of a unit: `[[unit.command]]` in slot order, as `(id, attr, factor)`. An empty list is none; the
/// caller decides whether that is allowed.
fn commands(what: &str, list: &[CommandDef]) -> Result<Vec<[u8; 3]>, TablesError> {
    bounded(format!("{what}: its number of commands"), list.len() as i64, 0, 255)?;
    list.iter()
        .enumerate()
        .map(|(slot, command)| -> Result<[u8; 3], TablesError> {
            let id = bounded(format!("{what}: command of slot {slot}, id"), command.id, 0, 255)?;
            let attr =
                bounded(format!("{what}: command of slot {slot}, attr"), command.attr, 0, 255)?;
            let factor =
                bounded(format!("{what}: command of slot {slot}, factor"), command.factor, 0, 255)?;
            Ok([id as u8, attr as u8, factor as u8])
        })
        .collect()
}

/// The command list's bytes (`kaioken-bp.md`, section 3): the count, the command ids, the attribute bytes, then one word
/// per slot whose low byte is the attack factor (the high byte is 0).
fn command_list(commands: &[[u8; 3]]) -> Vec<u8> {
    let count = commands.len() as u8;
    let mut bytes = vec![count];
    bytes.extend(commands.iter().map(|command| command[0]));
    bytes.extend(commands.iter().map(|command| command[1]));
    for command in commands {
        bytes.extend([command[2], 0]);
    }
    bytes
}

/// The bytes of a command list of `commands`, in the layout the game reads (`command_list`).
pub(crate) fn command_list_bytes(commands: &[[u8; 3]]) -> Vec<u8> {
    command_list(commands)
}

/// The tiles of the plain text `text` as the game reads them in its strings and names.
///
/// # Errors
///
/// [`TablesError`] for a character without a tile, or a slot or portrait in the text.
pub fn plain_tiles(text: &str) -> Result<Vec<u8>, TablesError> {
    tiles_of("the text", text)
}

/// A name as the game reads it: a length byte, then that many tiles (`names.md`). Plain text only, at least one tile and
/// at most [`NAME_CELLS`].
pub(crate) fn name_bytes(what: &str, text: &str) -> Result<Vec<u8>, TablesError> {
    let tiles = tiles_of(&format!("{what}: the name"), text)?;
    if tiles.is_empty() {
        return Err(TablesError::Row(format!("{what}: the name is empty")));
    }
    bounded(
        format!("{what}: the length of the name in tiles"),
        tiles.len() as i64,
        1,
        NAME_CELLS as i64,
    )?;
    let mut bytes = vec![tiles.len() as u8];
    bytes.extend(tiles);
    Ok(bytes)
}

/// The tiles of the plain text `text`, which `what` names.
fn tiles_of(what: &str, text: &str) -> Result<Vec<u8>, TablesError> {
    let pieces = line(text).map_err(|error| {
        TablesError::Row(format!("{what} `{text}` does not encode: {}", describe(&error)))
    })?;
    pieces
        .into_iter()
        .map(|piece| match piece {
            Piece::Tile(code) => Ok(code),
            _ => Err(TablesError::Row(format!(
                "{what} `{text}` holds a slot or a portrait; it is plain text"
            ))),
        })
        .collect()
}

/// Why a name does not encode, in words.
fn describe(error: &LineError) -> String {
    match error {
        LineError::Character { ch, column } => {
            format!("the character `{ch}` at column {column} has no tile")
        }
        LineError::Unclosed => "a `{` has no `}`".to_owned(),
        LineError::Token(token) => format!("{token} is not a token"),
    }
}

/// A `[[attack]]`: its item is its KI cost, the original attack whose effect and animation it uses, and its name. The
/// name's pointer is the item's address plus two (see the redirectors).
fn attack(def: &AttackDef) -> Result<Vec<Compiled>, TablesError> {
    let id = bounded("attack id".to_owned(), def.id, 0, MAX_ID)?;
    let what = format!("attack {id}");
    let ki = bounded(format!("{what}: ki"), def.ki, 0, MAX8)? as u8;
    let like =
        bounded(format!("{what}: animation_like"), def.animation_like, 0, EFFECT_ENTRIES - 1)?;
    let mut bytes = vec![ki, like as u8];
    bytes.extend(name_bytes(&what, &def.name)?);
    let id = id as u16;
    let mut items = vec![Compiled { family: Family::Attack, id, bytes }];
    items.extend(attack_rules(&what, id, def)?);
    Ok(items)
}

/// The rules of a `[[attack]]` ([`Family::AttackRules`]), none for an attack without one.
fn attack_rules(what: &str, id: u16, def: &AttackDef) -> Result<Option<Compiled>, TablesError> {
    let byte = |field: &str, value: i64, max: i64| {
        Ok::<_, TablesError>(bounded(format!("{what}: {field}"), value, 0, max)? as u8)
    };
    let drain_hp = byte("drain_hp", def.drain_hp, 100)?;
    let drain_ki = byte("drain_ki", def.drain_ki, MAX8)?;
    let hp_cost = byte("hp_cost", def.hp_cost, 100)?;
    let flags = [(def.stun, ATTACK_STUN), (def.charge, ATTACK_CHARGE), (def.first, ATTACK_FIRST)]
        .into_iter()
        .filter_map(|(on, bit)| on.then_some(bit))
        .fold(0, |flags, bit| flags | bit);
    // The game's command 0 stands for no choice, which a charge could not be told from.
    if def.charge && id == 0 {
        return Err(TablesError::Row(format!("{what}: the plain attack cannot be charged")));
    }
    let mut bytes = vec![flags, drain_hp, drain_ki, hp_cost, 0];
    match (def.charge, def.charge_message) {
        (true, Some(message)) => {
            let what = format!("{what}: charge_message");
            let message = bounded(what, message, FIRST_PACK_MESSAGE, MAX_MESSAGE)? as u16;
            bytes.extend(message.to_le_bytes());
        }
        (true, None) => {
            return Err(TablesError::Row(format!("{what}: charge needs a charge_message")));
        }
        (false, Some(_)) => {
            let why = "charge_message is for an attack with charge";
            return Err(TablesError::Row(format!("{what}: {why}")));
        }
        (false, None) => {}
    }
    if let Some(message) = def.announce {
        let what = format!("{what}: announce");
        let message = bounded(what, message, FIRST_PACK_MESSAGE, MAX_MESSAGE)? as u16;
        bytes[0] |= ATTACK_ANNOUNCE;
        bytes.resize(ATTACK_ANNOUNCE_AT as usize, 0);
        bytes.extend(message.to_le_bytes());
    }
    let any = bytes.iter().any(|&byte| byte != 0);
    Ok(any.then_some(Compiled { family: Family::AttackRules, id, bytes }))
}

/// A `[[group]]`: its units, in order, at the screen positions the game gives a group of their number (see
/// [`positions`]); the other slots are `$FF`.
fn group(def: &GroupDef) -> Result<Vec<Compiled>, TablesError> {
    let id = bounded("group id".to_owned(), def.id, 0, MAX_ID)?;
    let what = format!("group {id}");
    bounded(format!("{what}: its number of units"), def.units.len() as i64, 1, 5)?;
    let slots = positions(def.units.len());
    let mut bytes = vec![0xFF_u8; 5];
    for (&slot, &unit) in slots.iter().zip(&def.units) {
        bytes[slot] = bounded(format!("{what}: unit of position {slot}"), unit, 0, MAX_ID)? as u8;
    }
    let id = id as u16;
    let mut items = vec![Compiled { family: Family::Group, id, bytes }];
    let loot = match def.loot {
        Some(chance) => bounded(format!("{what}: loot"), chance, 1, 100)? as u8,
        None => 0,
    };
    if def.normal_attacks || loot != 0 {
        let flags = if def.normal_attacks { GROUP_NORMAL_ATTACKS } else { 0 };
        items.push(Compiled { family: Family::GroupRules, id, bytes: vec![flags, loot] });
    }
    Ok(items)
}

/// The screen positions (the slots of the five-byte group) of the `count` enemies of a group, in order: 1 enemy in slot 0;
/// 2 in slots 1 and 2; 3 in slots 0, 3 and 4; 4 in slots 1 to 4; 5 in all (`units.md`, encounter groups). The battle
/// reads the slots for the count it counts, so the units of a group sit there.
fn positions(count: usize) -> &'static [usize] {
    match count {
        1 => &[0],
        2 => &[1, 2],
        3 => &[0, 3, 4],
        4 => &[1, 2, 3, 4],
        _ => &[0, 1, 2, 3, 4],
    }
}

/// A `[[character]]`: its level cap, and its 100 level rows (from the rows or from the curve).
fn character(def: &CharacterDef) -> Result<Vec<Compiled>, TablesError> {
    let id = bounded("character id".to_owned(), def.id, 0, MAX_CHARACTER)?;
    let what = format!("character {id}");
    let most = i64::from(ssd_menus::levels::LEVEL_MAX);
    let cap = bounded(format!("{what}: cap"), def.cap, 1, most)? as u16;
    let levels =
        character_levels(&what, "character", def.curve.as_ref(), &def.row, &def.row_override)?;
    Ok(level_slots(id as u16, &levels, cap))
}

/// The level rows a `[[character]]` or a `[[chapter.cast]]` gives (`table` names the form in the refusals): the rows, or
/// the curve and its overrides, never both.
pub(crate) fn character_levels(
    what: &str,
    table: &str,
    curve: Option<&CurveDef>,
    row: &[RowDef],
    row_override: &[OverrideDef],
) -> Result<CharacterLevels, TablesError> {
    let rows = match (curve, row.is_empty()) {
        (Some(curve), true) => expand(what, curve, row_override)?,
        (None, false) => {
            if !row_override.is_empty() {
                return Err(TablesError::Row(format!(
                    "{what}: `row_override` goes with `[{table}.curve]`; with rows, give every row"
                )));
            }
            from_rows(what, row)?
        }
        (Some(_), false) => {
            return Err(TablesError::Row(format!(
                "{what}: give either the rows (`[[{table}.row]]`) or the curve (`[{table}.curve]`), not both"
            )));
        }
        (None, true) => {
            return Err(TablesError::Row(format!(
                "{what}: give its level rows (`[[{table}.row]]`, {LEVELS} of them) or its `[{table}.curve]`"
            )));
        }
    };
    Ok(CharacterLevels(rows))
}

/// The slots of the levels of character `id`: its rows and its cap. A cap past the rows ([`LEVELS`]) does not fit the
/// byte the original's checks read and the record's level: that byte is 99 and the cap is in a second slot
/// ([`Family::LevelCapWide`], two bytes).
pub(crate) fn level_slots(id: u16, levels: &CharacterLevels, cap: u16) -> Vec<Compiled> {
    let bytes = levels.0.iter().flat_map(|row| row.bytes()).collect();
    let wide = usize::from(cap) > LEVELS;
    let byte = if wide { ssd_menus::levels::RECORD_LEVEL_MAX } else { cap as u8 };
    let mut slots = vec![
        Compiled { family: Family::LevelRows, id, bytes },
        Compiled { family: Family::LevelCap, id, bytes: vec![byte] },
    ];
    if wide {
        let bytes = cap.to_le_bytes().to_vec();
        slots.push(Compiled { family: Family::LevelCapWide, id, bytes });
    }
    slots
}

/// The level table of a character: one row per level 1 to [`LEVELS`], checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterLevels(Vec<LevelRow>);

impl CharacterLevels {
    /// The row of `level` (1 to [`LEVELS`]), `None` for any other.
    #[must_use]
    pub fn row(&self, level: u8) -> Option<LevelRow> {
        self.0.get(usize::from(level).checked_sub(1)?).copied()
    }

    /// The rows, level 1 first.
    #[must_use]
    pub fn rows(&self) -> &[LevelRow] {
        &self.0
    }

    /// What the law of the level cap goes on from past the last row.
    #[must_use]
    pub fn anchor(&self) -> Option<ssd_menus::levels::Anchor> {
        ssd_menus::levels::Anchor::of_rows(
            self.0.iter().map(|row| {
                (u64::from(row.bp), u64::from(row.exp), row.hp, u64::from(row.ki), row.tie)
            }),
        )
    }
}

/// The rows of a character given row by row: exactly [`LEVELS`] of them, level 1 first.
fn from_rows(what: &str, defs: &[RowDef]) -> Result<Vec<LevelRow>, TablesError> {
    if defs.len() != LEVELS {
        return Err(TablesError::Row(format!(
            "{what}: the level rows are {LEVELS} (levels 1 to {LEVELS}), the file has {}",
            defs.len()
        )));
    }
    let rows = defs
        .iter()
        .enumerate()
        .map(|(index, def)| -> Result<LevelRow, TablesError> {
            let level = index + 1;
            let at = |field: &str| format!("{what}, level {level}: {field}");
            Ok(LevelRow {
                bp: bounded(at("bp"), def.bp, 0, MAX24)? as u32,
                exp: bounded(at("exp"), def.exp, 0, MAX24)? as u32,
                hp: bounded(at("hp"), def.hp, 0, MAX16)? as u16,
                ki: bounded(at("ki"), def.ki, 0, MAX16)? as u16,
                tie: bounded(at("tie"), def.tie, 0, MAX8)? as u8,
            })
        })
        .collect::<Result<Vec<_>, TablesError>>()?;
    first_level_starts_at_zero(what, &rows)?;
    Ok(rows)
}

/// The rows of a character from its curve, then its overrides: one row per level 1 to [`LEVELS`].
fn expand(
    what: &str,
    curve: &CurveDef,
    overrides: &[OverrideDef],
) -> Result<Vec<LevelRow>, TablesError> {
    let mut rows = Vec::with_capacity(LEVELS);
    for level in 1..=LEVELS {
        rows.push(LevelRow {
            bp: curve_value(what, "bp", curve.bp, level, MAX24)? as u32,
            exp: curve_value(what, "exp", curve.exp, level, MAX24)? as u32,
            hp: curve_value(what, "hp", curve.hp, level, MAX16)? as u16,
            ki: curve_value(what, "ki", curve.ki, level, MAX16)? as u16,
            tie: bounded(format!("{what}: tie"), curve.tie, 0, MAX8)? as u8,
        });
    }
    let mut overridden = BTreeSet::new();
    for over in overrides {
        let level =
            bounded(format!("{what}: the level of a row_override"), over.level, 1, LEVELS as i64)?
                as usize;
        if !overridden.insert(level) {
            return Err(TablesError::Row(format!("{what}: level {level} is overridden twice")));
        }
        let at = |field: &str| format!("{what}, level {level}: {field}");
        let row = &mut rows[level - 1];
        if let Some(bp) = over.bp {
            row.bp = bounded(at("bp"), bp, 0, MAX24)? as u32;
        }
        if let Some(exp) = over.exp {
            row.exp = bounded(at("exp"), exp, 0, MAX24)? as u32;
        }
        if let Some(hp) = over.hp {
            row.hp = bounded(at("hp"), hp, 0, MAX16)? as u16;
        }
        if let Some(ki) = over.ki {
            row.ki = bounded(at("ki"), ki, 0, MAX16)? as u16;
        }
        if let Some(tie) = over.tie {
            row.tie = bounded(at("tie"), tie, 0, MAX8)? as u8;
        }
    }
    first_level_starts_at_zero(what, &rows)?;
    Ok(rows)
}

/// `formula` at `level`, rounded half away from zero, refused when it is not a number or is outside 0 to `max`.
fn curve_value(
    what: &str,
    field: &str,
    formula: Formula,
    level: usize,
    max: i64,
) -> Result<i64, TablesError> {
    let x = formula.a + formula.b * (level as f64).powf(formula.c);
    let value = x.round();
    if !x.is_finite() || value < 0.0 || value > max as f64 {
        return Err(TablesError::Row(format!(
            "{what}: the curve of `{field}` gives {x} at level {level}, it must be 0 to {max}"
        )));
    }
    Ok(value as i64)
}

/// Level 1 begins at 0 EXP (`characters.md`): a row set that starts above 0 is refused.
fn first_level_starts_at_zero(what: &str, rows: &[LevelRow]) -> Result<(), TablesError> {
    match rows.first() {
        Some(row) if row.exp != 0 => Err(TablesError::Row(format!(
            "{what}: the EXP of level 1 is {}, it must be 0 (level 1 begins at 0)",
            row.exp
        ))),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tile codes of `text`, as a name is written (the encoder's own, not a copy of the font).
    fn tiles(text: &str) -> Vec<u8> {
        line(text)
            .unwrap()
            .into_iter()
            .map(|piece| match piece {
                Piece::Tile(code) => code,
                other => panic!("{other:?}"),
            })
            .collect()
    }

    /// The item of `family` and `id` in `items`.
    fn item(items: &[Compiled], family: Family, id: u16) -> Vec<u8> {
        items
            .iter()
            .find(|item| item.family == family && item.id == id)
            .unwrap_or_else(|| panic!("no {family:?} {id}"))
            .bytes
            .clone()
    }

    /// A character's rows of a curve with the given formulas and no overrides.
    fn curve_file(id: u8, hp: &str, exp: &str) -> String {
        format!(
            "[[character]]\nid = {id}\ncap = 100\n[character.curve]\n\
             hp = {hp}\nki = {{ a = 4, b = 0, c = 1 }}\nbp = {{ a = 0, b = 100, c = 1 }}\nexp = {exp}\n"
        )
    }

    /// Every `[[unit]]` of the tests: a new unit with two commands, the rest of a replaced unit.
    const GUARD: &str = r#"
[[unit]]
id = 105
name = "Guard"
class = 1
level = 5
hp = 300
bp = 100000
ki = 50
defence = 30
tie = 7
exp = 1234
sprite_like = 4
[[unit.command]]
id = 0
attr = 16
factor = 4
[[unit.command]]
id = 1
attr = 15
factor = 6
"#;

    #[test]
    fn a_unit_row_is_its_fourteen_bytes_then_its_sprite_and_its_command_list_is_written_out() {
        let items = compile(GUARD).unwrap();
        assert_eq!(
            item(&items, Family::Unit, 105),
            [
                1, 5, // class, level
                0x2C, 0x01, // HP 300
                0xA0, 0x86, 0x01, // BP 100000, 24 bits low first
                0x32, 0x00, // KI 50
                30, 7, // defence, tie
                0xD2, 0x04, 0x00, // EXP 1234, 24 bits low first
                4,    // the sprite: unit 4
            ]
        );
        assert_eq!(
            item(&items, Family::CommandList, 105),
            [
                2, // two slots
                0x00, 0x01, // the command ids
                0x10, 0x0F, // the attribute bytes
                0x04, 0x00, 0x06, 0x00, // the factors, one word each
            ]
        );
        let mut name = vec![5];
        name.extend(tiles("Guard"));
        assert_eq!(item(&items, Family::UnitName, 105), name);
    }

    #[test]
    fn a_replaced_unit_without_a_sprite_or_commands_keeps_the_originals_list_and_sprite() {
        let text = r#"
[[unit]]
id = 4
name = "Saibaman"
class = 0
level = 1
hp = 1
bp = 1
ki = 0
defence = 0
tie = 0
exp = 0
"#;
        let items = compile(text).unwrap();
        assert_eq!(items.len(), 2, "the row and the name, no command list");
        assert_eq!(item(&items, Family::Unit, 4)[14], NO_SPRITE);
    }

    #[test]
    fn a_group_puts_its_units_in_the_positions_its_count_names() {
        let group = |units: &str| {
            let items = compile(&format!(
                "[[group]]
id = 112
units = [{units}]
"
            ))
            .unwrap();
            item(&items, Family::Group, 112)
        };
        assert_eq!(group("105"), [105, 0xFF, 0xFF, 0xFF, 0xFF], "one enemy: slot 0");
        assert_eq!(group("105, 106"), [0xFF, 105, 106, 0xFF, 0xFF], "two: slots 1 and 2");
        assert_eq!(group("1, 2, 3"), [1, 0xFF, 0xFF, 2, 3], "three: slots 0, 3 and 4");
        assert_eq!(group("1, 2, 3, 4"), [0xFF, 1, 2, 3, 4], "four: slots 1 to 4");
        assert_eq!(group("1, 2, 3, 4, 5"), [1, 2, 3, 4, 5], "five: all");
    }

    #[test]
    fn a_group_with_loot_keeps_its_chance_in_the_rules_slot() {
        let text = "[[group]]
id = 112
units = [105]
loot = 60
                    [[group]]
id = 113
units = [105]
normal_attacks = true
loot = 100
";
        let items = compile(text).unwrap();
        assert_eq!(item(&items, Family::GroupRules, 112), [0, 60]);
        assert_eq!(item(&items, Family::GroupRules, 113), [GROUP_NORMAL_ATTACKS, 100]);
        for bad in ["0", "101"] {
            let text = format!(
                "[[group]]
id = 112
units = [105]
loot = {bad}
"
            );
            let error = compile(&text).unwrap_err().to_string();
            assert!(error.contains("group 112: loot"), "{error}");
        }
    }

    #[test]
    fn a_group_with_normal_attacks_has_a_rules_slot_and_the_others_none() {
        let items = compile(
            "[[group]]
id = 112
units = [105]
normal_attacks = true
             [[group]]
id = 113
units = [105]
             [[group]]
id = 114
units = [105]
normal_attacks = false
",
        )
        .unwrap();
        assert_eq!(item(&items, Family::Group, 112), [105, 0xFF, 0xFF, 0xFF, 0xFF], "the units");
        assert_eq!(item(&items, Family::GroupRules, 112), [GROUP_NORMAL_ATTACKS, 0]);
        let rules = items.iter().filter(|item| item.family == Family::GroupRules).count();
        assert_eq!(rules, 1, "only the group that asks for it");
        compile(
            "[[group]]
id = 112
units = [105]
normal_attacks = 1
",
        )
        .unwrap_err();
    }

    #[test]
    fn an_attack_is_its_ki_its_animation_then_its_name() {
        let text = "[[attack]]\nid = 69\nname = \"Guard Blow\"\nki = 10\nanimation_like = 14\n";
        let items = compile(text).unwrap();
        let mut bytes = vec![10, 14, 10];
        bytes.extend(tiles("Guard Blow"));
        assert_eq!(item(&items, Family::Attack, 69), bytes);
    }

    #[test]
    fn a_name_is_plain_text_of_one_to_fifteen_tiles() {
        let fifteen = "A".repeat(NAME_CELLS);
        let text =
            format!("[[attack]]\nid = 70\nname = \"{fifteen}\"\nki = 1\nanimation_like = 0\n");
        assert!(compile(&text).is_ok(), "fifteen tiles");
        let sixteen = "A".repeat(NAME_CELLS + 1);
        let text =
            format!("[[attack]]\nid = 70\nname = \"{sixteen}\"\nki = 1\nanimation_like = 0\n");
        assert!(matches!(compile(&text), Err(TablesError::Range { value: 16, max: 15, .. })));
        let slot = "[[attack]]\nid = 70\nname = \"a{number:1}\"\nki = 1\nanimation_like = 0\n";
        assert!(
            matches!(compile(slot), Err(TablesError::Row(message)) if message.contains("plain text"))
        );
        let empty = "[[attack]]\nid = 70\nname = \"\"\nki = 1\nanimation_like = 0\n";
        assert!(
            matches!(compile(empty), Err(TablesError::Row(message)) if message.contains("empty"))
        );
        let symbol = "[[attack]]\nid = 70\nname = \"a:b\"\nki = 1\nanimation_like = 0\n";
        assert!(
            matches!(compile(symbol), Err(TablesError::Row(message)) if message.contains("column 2"))
        );
    }

    #[test]
    fn a_curve_is_expanded_for_levels_1_48_and_100_and_rounded() {
        let text = curve_file(0, "{ a = 80, b = 12, c = 1 }", "{ a = -10, b = 10, c = 2 }");
        let items = compile(&text).unwrap();
        let rows = item(&items, Family::LevelRows, 0);
        assert_eq!(rows.len(), LEVELS * 11, "100 rows of 11 bytes");
        let row = |level: usize| &rows[(level - 1) * 11..level * 11];
        // Level 1: BP 100, EXP 0, HP 92, KI 4, tie 0.
        assert_eq!(row(1), [100, 0, 0, 0, 0, 0, 92, 0, 4, 0, 0]);
        // Level 48: BP 4800, EXP 10 * (48^2 - 1) = 23030 (0x59F6), HP 80 + 12 * 48 = 656.
        assert_eq!(row(48), [0xC0, 0x12, 0, 0xF6, 0x59, 0, 0x90, 0x02, 4, 0, 0]);
        // Level 100: BP 10000, EXP 10 * (100^2 - 1) = 99990 (0x018696), HP 1280.
        assert_eq!(row(100), [0x10, 0x27, 0, 0x96, 0x86, 0x01, 0x00, 0x05, 4, 0, 0]);
        assert_eq!(item(&items, Family::LevelCap, 0), [100]);
    }

    #[test]
    fn a_fraction_rounds_half_away_from_zero_and_the_curve_may_not_pass_the_24_bit_exp() {
        let text = curve_file(1, "{ a = 0.5, b = 0, c = 1 }", "{ a = -2000, b = 2000, c = 1 }");
        let items = compile(&text).unwrap();
        assert_eq!(item(&items, Family::LevelRows, 1)[6], 1, "0.5 rounds to 1");
        let too_big = curve_file(0, "{ a = 80, b = 12, c = 1 }", "{ a = -2000, b = 2000, c = 2 }");
        // 2000 * (91^2 - 1) = 16_560_000 fits; 2000 * (92^2 - 1) = 16_926_000 passes 16 777 215 at level 92.
        match compile(&too_big) {
            Err(TablesError::Row(message)) => {
                assert!(message.contains("exp") && message.contains("level 92"), "{message}");
                assert!(message.contains("16777215"), "{message}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_exp_of_level_one_must_be_zero() {
        let text = curve_file(0, "{ a = 80, b = 12, c = 1 }", "{ a = 5, b = 10, c = 2 }");
        assert!(
            matches!(compile(&text), Err(TablesError::Row(message)) if message.contains("level 1"))
        );
    }

    #[test]
    fn a_row_override_changes_only_its_level_and_only_with_a_curve() {
        let text = format!(
            "{}\n[[character.row_override]]\nlevel = 48\nhp = 900\n",
            curve_file(0, "{ a = 80, b = 12, c = 1 }", "{ a = -10, b = 10, c = 2 }")
        );
        let items = compile(&text).unwrap();
        let rows = item(&items, Family::LevelRows, 0);
        assert_eq!(&rows[47 * 11 + 6..47 * 11 + 8], [0x84, 0x03], "900 at level 48");
        assert_eq!(&rows[46 * 11 + 6..46 * 11 + 8], [0x84, 0x02], "644 at level 47 is unchanged");
        let twice = format!("{text}[[character.row_override]]\nlevel = 48\nki = 9\n");
        assert!(
            matches!(compile(&twice), Err(TablesError::Row(message)) if message.contains("twice"))
        );
        let with_rows = format!(
            "[[character]]\nid = 0\ncap = 1\n[[character.row_override]]\nlevel = 1\nhp = 1\n{}",
            rows_text(100)
        );
        assert!(
            matches!(compile(&with_rows), Err(TablesError::Row(message)) if message.contains("row_override"))
        );
    }

    #[test]
    fn a_characters_cap_goes_up_to_999_with_a_second_slot_past_100() {
        let hundred = curve_file(0, "{ a = 1, b = 0, c = 1 }", "{ a = -10, b = 10, c = 1 }");
        let narrow = compile(&hundred).unwrap();
        assert_eq!(item(&narrow, Family::LevelCap, 0), [100]);
        assert!(!narrow.iter().any(|slot| slot.family == Family::LevelCapWide));
        let wide = compile(&hundred.replace("cap = 100", "cap = 999")).unwrap();
        assert_eq!(item(&wide, Family::LevelCap, 0), [99], "the byte the original's checks read");
        assert_eq!(item(&wide, Family::LevelCapWide, 0), 999_u16.to_le_bytes());
        assert_eq!(item(&wide, Family::LevelRows, 0).len(), 1100, "still 100 rows");
    }

    /// `count` level rows in the `[[character.row]]` form, all zero.
    fn rows_text(count: usize) -> String {
        "[[character.row]]\nbp = 0\nexp = 0\nhp = 1\nki = 0\ntie = 0\n".repeat(count)
    }

    #[test]
    fn rows_given_row_by_row_are_exactly_one_hundred_and_start_at_zero_exp() {
        let text = format!("[[character]]\nid = 0\ncap = 100\n{}", rows_text(100));
        let items = compile(&text).unwrap();
        assert_eq!(item(&items, Family::LevelRows, 0).len(), 1100);
        let short = format!("[[character]]\nid = 0\ncap = 100\n{}", rows_text(99));
        assert!(
            matches!(compile(&short), Err(TablesError::Row(message)) if message.contains("99"))
        );
        let neither = "[[character]]\nid = 0\ncap = 100\n";
        assert!(
            matches!(compile(neither), Err(TablesError::Row(message)) if message.contains("level rows"))
        );
        let both = format!(
            "[[character]]\nid = 0\ncap = 100\n{}[character.curve]\nhp = {{ a = 1, b = 0, c = 1 }}\n\
             ki = {{ a = 1, b = 0, c = 1 }}\nbp = {{ a = 1, b = 0, c = 1 }}\nexp = {{ a = 0, b = 0, c = 1 }}\n",
            rows_text(100)
        );
        assert!(
            matches!(compile(&both), Err(TablesError::Row(message)) if message.contains("not both"))
        );
        let exp_at_one = format!(
            "[[character]]\nid = 0\ncap = 100\n{}",
            rows_text(100).replacen("exp = 0", "exp = 3", 1)
        );
        assert!(
            matches!(compile(&exp_at_one), Err(TablesError::Row(message)) if message.contains("level 1"))
        );
    }

    /// The Guard sample with the line `field = ...` set to `field = value`.
    fn guard_with(field: &str, value: &str) -> String {
        GUARD
            .lines()
            .map(|line| {
                if line.starts_with(&format!("{field} = ")) {
                    format!("{field} = {value}")
                } else {
                    line.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn every_range_error_names_its_table_id_and_field() {
        let cases: Vec<(String, &str)> = vec![
            (guard_with("hp", "70000"), "unit 105: hp is 70000"),
            (guard_with("bp", "16777216"), "unit 105: bp is 16777216"),
            (guard_with("class", "7"), "unit 105: class is 7"),
            (guard_with("level", "256"), "unit 105: level is 256"),
            (guard_with("ki", "-1"), "unit 105: ki is -1"),
            (guard_with("defence", "300"), "unit 105: defence is 300"),
            (guard_with("tie", "300"), "unit 105: tie is 300"),
            (guard_with("exp", "16777216"), "unit 105: exp is 16777216"),
            (guard_with("sprite_like", "105"), "unit 105: sprite_like is 105"),
            (GUARD.replace("id = 105", "id = 255"), "unit id is 255"),
            (
                GUARD.replace("factor = 6", "factor = 256"),
                "unit 105: command of slot 1, factor is 256",
            ),
            (GUARD.replace("attr = 15", "attr = -1"), "unit 105: command of slot 1, attr is -1"),
            (GUARD.replace("id = 1\n", "id = 300\n"), "unit 105: command of slot 1, id is 300"),
        ];
        for (text, expected) in cases {
            match compile(&text) {
                Err(error) => {
                    assert!(error.to_string().contains(expected), "{error} (want {expected})");
                }
                Ok(_) => panic!("accepted, want {expected}"),
            }
        }
    }

    #[test]
    fn a_new_unit_needs_a_sprite_and_commands_and_a_repeated_id_is_refused() {
        let no_sprite = GUARD.replace("sprite_like = 4\n", "");
        assert!(
            matches!(compile(&no_sprite), Err(TablesError::Row(message)) if message.contains("sprite_like"))
        );
        let no_commands = GUARD.split("[[unit.command]]").next().unwrap().to_owned();
        assert!(
            matches!(compile(&no_commands), Err(TablesError::Row(message)) if message.contains("command list"))
        );
        let twice = format!("{GUARD}{GUARD}");
        assert!(
            matches!(compile(&twice), Err(TablesError::Row(message)) if message.contains("105 is given twice"))
        );
    }

    #[test]
    fn an_attack_borrows_only_from_the_attacks_the_effect_table_has() {
        // `1D:8E3A` has 65 entries: past it the read would take the next table's bytes for an effect.
        let attack = |like: u8| {
            format!(
                "[[attack]]
id = 70
name = \"A\"
ki = 1
animation_like = {like}
"
            )
        };
        assert!(compile(&attack(64)).is_ok());
        for like in 65..=69 {
            let Err(error) = compile(&attack(like)) else { panic!("accepted {like}") };
            let want = format!("attack 70: animation_like is {like}, it must be 0 to 64");
            assert!(error.to_string().contains(&want), "{error}");
        }
    }

    #[test]
    fn attacks_groups_and_characters_have_their_own_ranges() {
        let cases = [
            (
                "[[attack]]\nid = 68\nname = \"A\"\nki = 1\nanimation_like = 65\n",
                "animation_like is 65",
            ),
            (
                "[[attack]]\nid = 255\nname = \"A\"\nki = 1\nanimation_like = 0\n",
                "attack id is 255",
            ),
            (
                "[[attack]]\nid = 70\nname = \"A\"\nki = 256\nanimation_like = 0\n",
                "attack 70: ki is 256",
            ),
            ("[[group]]\nid = 255\nunits = [1]\n", "group id is 255"),
            ("[[group]]\nid = 112\nunits = [1, 2, 3, 4, 5, 6]\n", "its number of units is 6"),
            ("[[group]]\nid = 112\nunits = []\n", "its number of units is 0"),
            ("[[group]]\nid = 112\nunits = [255]\n", "unit of position 0 is 255"),
            ("[[character]]\nid = 12\ncap = 1\n", "character id is 12"),
            ("[[character]]\nid = 0\ncap = 0\n", "character 0: cap is 0"),
            ("[[character]]\nid = 0\ncap = 1000\n", "character 0: cap is 1000"),
        ];
        for (text, expected) in cases {
            match compile(text) {
                Err(error) => {
                    assert!(error.to_string().contains(expected), "{error} (want {expected})");
                }
                Ok(_) => panic!("accepted, want {expected}"),
            }
        }
    }

    #[test]
    fn commands_drop_takes_moves_out_of_the_original_list_before_the_new_ones() {
        let mut rom = vec![0_u8; 0x10_0000];
        let at = |address: usize| 2 * 0x8000 + address - 0x8000;
        rom[at(0xB7D2 + 4)..at(0xB7D2 + 6)].copy_from_slice(&0xC000_u16.to_le_bytes());
        rom[at(0xC000)..at(0xC000) + 9].copy_from_slice(&[2, 0x00, 0x33, 0x10, 0x11, 4, 0, 24, 0]);
        let alone = "[[unit]]\nid = 2\ncommands_append = true\ncommands_drop = [0x33]\n";
        let compiled = compile(alone).unwrap();
        assert_eq!(appended_command_list(&rom, 2, &compiled[0].bytes).unwrap(), [1, 0, 0x10, 4, 0]);
        let with = "[[unit]]\nid = 2\ncommands_append = true\ncommands_drop = [0x33]\n[[unit.command]]\nid = 5\nattr = 1\nfactor = 2\n";
        let compiled = compile(with).unwrap();
        assert_eq!(
            appended_command_list(&rom, 2, &compiled[0].bytes).unwrap(),
            [2, 0, 5, 0x10, 1, 4, 0, 2, 0]
        );
        for (text, expected) in [
            ("[[unit]]\nid = 2\ncommands_only = true\ncommands_drop = [1]\n", "commands_append"),
            ("[[unit]]\nid = 200\ncommands_append = true\ncommands_drop = [1]\n", "original unit"),
        ] {
            let error = compile(text).unwrap_err().to_string();
            assert!(error.contains(expected), "{error} (want {expected})");
        }
    }

    #[test]
    fn commands_append_joins_the_new_slots_after_the_original_list_read_from_the_rom() {
        // A made-up 1 MiB ROM: unit 2's pointer at 02:B7D2 + 4 leads to a two-slot list at 02:C000.
        let mut rom = vec![0_u8; 0x10_0000];
        let at = |address: usize| 2 * 0x8000 + address - 0x8000;
        rom[at(0xB7D2 + 4)..at(0xB7D2 + 6)].copy_from_slice(&0xC000_u16.to_le_bytes());
        rom[at(0xC000)..at(0xC000) + 9].copy_from_slice(&[2, 0x00, 0x05, 0x10, 0x11, 4, 0, 24, 0]);
        let text = "[[unit]]
id = 2
commands_append = true
[[unit.command]]
id = 0x33
attr = 0xFF
factor = 255
";
        let compiled = compile(text).unwrap();
        assert_eq!(compiled[0].family, Family::CommandAppend);
        let joined = appended_command_list(&rom, 2, &compiled[0].bytes).unwrap();
        assert_eq!(joined, [3, 0x00, 0x05, 0x33, 0x10, 0x11, 0xFF, 4, 0, 24, 0, 255, 0]);
        let both = "[[unit]]
id = 2
commands_only = true
commands_append = true
[[unit.command]]
id = 1
attr = 1
factor = 1
";
        assert!(compile(both).is_err());
    }

    #[test]
    fn a_commands_only_unit_is_the_command_list_of_an_original_unit_and_nothing_else() {
        let text = "[[unit]]\nid = 59\ncommands_only = true\n\
            [[unit.command]]\nid = 0\nattr = 16\nfactor = 8\n\
            [[unit.command]]\nid = 255\nattr = 255\nfactor = 255\n";
        let items = compile(text).unwrap();
        assert_eq!(
            items,
            [Compiled {
                family: Family::CommandList,
                id: 59,
                bytes: vec![2, 0x00, 0xFF, 0x10, 0xFF, 0x08, 0x00, 0xFF, 0x00],
            }],
            "the count, the ids, the attributes, then the factor words; no row, no name"
        );
    }

    #[test]
    fn a_commands_only_unit_refuses_a_stat_a_new_id_and_an_empty_list() {
        let base = "[[unit.command]]\nid = 0\nattr = 16\nfactor = 8\n";
        let with_hp = format!("[[unit]]\nid = 59\ncommands_only = true\nhp = 5\n{base}");
        assert!(
            matches!(compile(&with_hp), Err(TablesError::Row(message)) if message.contains("unit 59: `commands_only` keeps the original's stats, name and sprite, so `hp` is not allowed")),
            "a stat is refused"
        );
        let new = format!("[[unit]]\nid = 105\ncommands_only = true\n{base}");
        assert!(
            matches!(compile(&new), Err(TablesError::Row(message)) if message.contains("unit 105 is a new unit")),
            "a new unit has no list to replace"
        );
        let empty = "[[unit]]\nid = 59\ncommands_only = true\n";
        assert!(
            matches!(compile(empty), Err(TablesError::Row(message)) if message.contains("needs its command list")),
            "the list is required"
        );
    }

    #[test]
    fn a_unit_that_gives_some_of_its_stats_is_refused_and_told_how_to_replace_its_list_alone() {
        let text = GUARD.replace("hp = 300\n", "");
        assert!(
            matches!(compile(&text), Err(TablesError::Row(message)) if message.contains("unit 105: its hp is missing") && message.contains("commands_only = true")),
        );
        let no_name = GUARD.replace("name = \"Guard\"\n", "");
        assert!(
            matches!(compile(&no_name), Err(TablesError::Row(message)) if message.contains("unit 105: its name is missing")),
        );
    }

    const SENZU: &str = r#"
[[object]]
id = 40
name = "Senzu"
attributes = 0xC8
price = 50
help = ["Restores all HP", "of one fighter."]
portrait = "art/hd/objects/senzu.png"
effect_like = 0
"#;

    #[test]
    fn an_object_row_compiles() {
        let items = compile(SENZU).unwrap();
        let mut row = vec![0xC8, 50, 0, 0, 5];
        row.extend(tiles("Senzu"));
        row.extend([0, 0, NO_WEARER]);
        assert_eq!(
            item(&items, Family::Object, 40),
            row,
            "attributes, price, model, defence, name"
        );
        let mut help = tiles("Restores all HP");
        help.push(0xFF);
        help.extend(tiles("of one fighter."));
        help.extend([0xFF, 0xFF]);
        assert_eq!(item(&items, Family::ObjectHelp, 40), help, "each line, then the page's end");
        assert_eq!(item(&items, Family::ObjectPortrait, 40), b"art/hd/objects/senzu.png");
        let free = compile(&SENZU.replace("price = 50\n", "")).unwrap();
        assert_eq!(item(&free, Family::Object, 40)[1], NO_PRICE, "no price");
        let rows = objects(SENZU).unwrap();
        assert_eq!((rows[0].id, rows[0].price, rows[0].effect_like), (40, Some(50), 0));
        assert_eq!(rows[0].help, ["Restores all HP", "of one fighter."]);
    }

    /// [`SENZU`] with the defence effect in place of a model: a battle object that asks for a member.
    fn armour() -> String {
        SENZU
            .replace("0xC8", "0x88")
            .replace("effect_like = 0", "effect = \"defence\"\namount = 20")
    }

    #[test]
    fn a_defence_object_compiles_with_the_amount_and_the_boosts_flow() {
        let mut row = vec![0x88, 50, 5, 20, 5];
        row.extend(tiles("Senzu"));
        row.extend([0, 0, NO_WEARER]);
        assert_eq!(item(&compile(&armour()).unwrap(), Family::Object, 40), row);
        let rows = objects(&armour()).unwrap();
        assert_eq!((rows[0].effect_like, rows[0].defence), (5, Some(20)));
        assert_eq!(objects(SENZU).unwrap()[0].defence, None);
        assert!(compile(&armour().replace("0x88", "0x8C")).is_ok(), "it may be one not to drop");
    }

    #[test]
    fn an_object_has_one_effect_and_a_defence_effect_its_amount_and_battle_use() {
        let armour = armour();
        let cases = [
            (format!("{armour}effect_like = 0\n"), "`effect_like` or `effect`, not both"),
            (SENZU.replace("effect_like = 0\n", ""), "needs `effect_like` or `effect`"),
            (armour.replace("\"defence\"", "\"speed\""), "`speed` is not an effect"),
            (armour.replace("amount = 20\n", ""), "needs its `amount`"),
            (armour.replace("amount = 20", "amount = 0"), "object 40: amount is 0"),
            (armour.replace("amount = 20", "amount = 256"), "object 40: amount is 256"),
            (format!("{SENZU}amount = 3\n"), "`amount` goes with `effect`"),
            (armour.replace("0x88", "0xC8"), "next battle"),
            (armour.replace("0x88", "0x80"), "attributes 0x88"),
            (armour.replace("0x88", "0x08"), "attributes 0x88"),
            (armour.replace("0x88", "0x98"), "attributes 0x88"),
        ];
        for (text, expected) in cases {
            match compile(&text) {
                Err(error) => {
                    assert!(error.to_string().contains(expected), "{error} (want {expected})");
                }
                Ok(_) => panic!("accepted, want {expected}"),
            }
        }
    }

    #[test]
    fn porunga_is_no_model_and_the_refusal_says_why() {
        let error = compile(&SENZU.replace("effect_like = 0", "effect_like = 15")).unwrap_err();
        let error = error.to_string();
        assert!(error.contains("object 40: effect_like 15") && error.contains("wishes"), "{error}");
        assert!(compile(&SENZU.replace("effect_like = 0", "effect_like = 14")).is_ok());
    }

    #[test]
    fn effect_like_over_32_is_refused() {
        let error = compile(&SENZU.replace("effect_like = 0", "effect_like = 33")).unwrap_err();
        assert!(error.to_string().contains("object 40: effect_like is 33"), "{error}");
    }

    #[test]
    fn an_objects_id_price_help_and_attributes_have_their_ranges() {
        let long = "A".repeat(HELP_CELLS + 1);
        let both = "\"Restores all HP\", \"of one fighter.\"";
        let cases = [
            (SENZU.replace("id = 40", "id = 39"), "object id is 39"),
            (SENZU.replace("id = 40", "id = 128"), "object id is 128"),
            (SENZU.replace("price = 50", "price = 255"), "object 40: price is 255"),
            (SENZU.replace("0xC8", "0xC9"), "bit 0"),
            (SENZU.replace("0xC8", "256"), "object 40: attributes is 256"),
            (SENZU.replace(both, ""), "1 to 3 lines"),
            (SENZU.replace(both, "\"a\", \"b\", \"c\", \"d\""), "1 to 3 lines"),
            (SENZU.replace("of one fighter.", &long), "16 cells"),
            (SENZU.replace("of one fighter.", "a{number:1}"), "plain text"),
            (format!("{SENZU}{SENZU}"), "object 40 is given twice"),
        ];
        for (text, expected) in cases {
            match compile(&text) {
                Err(error) => {
                    assert!(error.to_string().contains(expected), "{error} (want {expected})");
                }
                Ok(_) => panic!("accepted, want {expected}"),
            }
        }
    }

    #[test]
    fn an_unknown_key_and_a_wrong_type_are_refused_by_the_parser() {
        assert!(matches!(compile("[[unit]]\nid = 105\nfoo = 1\n"), Err(TablesError::Parse(_))));
        assert!(matches!(compile("[[unit]]\nid = \"105\"\n"), Err(TablesError::Parse(_))));
        assert!(matches!(compile("[[banana]]\nid = 1\n"), Err(TablesError::Parse(_))));
        assert!(compile("").unwrap().is_empty(), "an empty file has no slots");
    }

    /// A new unit's row with `extra` lines before its command list.
    fn android(extra: &str) -> String {
        format!(
            "[[unit]]
id = 105
name = \"Android\"
class = 1
level = 5
hp = 300
bp = 1000
ki = 50
             defence = 30
tie = 7
exp = 0
sprite_like = 4
{extra}             [[unit.command]]
id = 0
attr = 16
factor = 4
"
        )
    }

    #[test]
    fn an_attacks_rules_are_an_item_of_their_own() {
        let attack = |extra: &str| {
            compile(&format!(
                "[[attack]]
id = 70
name = \"Tail\"
ki = 0
animation_like = 3
{extra}"
            ))
        };
        let plain = attack("").unwrap();
        assert!(plain.iter().all(|item| item.family != Family::AttackRules), "no rule, no item");
        let idle = attack(
            "stun = false
drain_hp = 0
",
        )
        .unwrap();
        assert_eq!(idle, plain, "rules that say nothing are none");
        let items = attack(
            "drain_hp = 50
drain_ki = 30
stun = true
",
        )
        .unwrap();
        assert_eq!(item(&items, Family::AttackRules, 70), [ATTACK_STUN, 50, 30, 0, 0]);
        assert_eq!(item(&items, Family::Attack, 70), item(&plain, Family::Attack, 70));
        let items = attack(
            "hp_cost = 100
first = true
",
        )
        .unwrap();
        assert_eq!(item(&items, Family::AttackRules, 70), [ATTACK_FIRST, 0, 0, 100, 0]);
        // A move with its own announcement has that message after the charge's two bytes (0 without a charge).
        let items = attack(
            "announce = 3341
",
        )
        .unwrap();
        let [low, high] = 3341_u16.to_le_bytes();
        assert_eq!(
            item(&items, Family::AttackRules, 70),
            [ATTACK_ANNOUNCE, 0, 0, 0, 0, 0, 0, low, high]
        );
        // A charged move has its message after the five bytes.
        let items = attack(
            "charge = true
charge_message = 3340
first = true
",
        )
        .unwrap();
        let [low, high] = 3340_u16.to_le_bytes();
        let flags = ATTACK_CHARGE | ATTACK_FIRST;
        assert_eq!(item(&items, Family::AttackRules, 70), [flags, 0, 0, 0, 0, low, high]);
        for (extra, wanted) in [
            (
                "charge = true
",
                "attack 70: charge needs a charge_message",
            ),
            (
                "charge_message = 3340
",
                "attack 70: charge_message is for an attack with charge",
            ),
            (
                "charge = true
charge_message = 367
",
                "attack 70: charge_message is 367, it must be 368 to 16383",
            ),
        ] {
            assert_eq!(attack(extra).unwrap_err().to_string(), wanted);
        }
        let plain_charged = compile(
            "[[attack]]
id = 0
name = \"Blow\"
ki = 0
animation_like = 0
             charge = true
charge_message = 3340
",
        );
        assert_eq!(
            plain_charged.unwrap_err().to_string(),
            "attack 0: the plain attack cannot be charged"
        );
        for (extra, wanted) in [
            (
                "drain_hp = 101
",
                "attack 70: drain_hp is 101, it must be 0 to 100",
            ),
            (
                "drain_ki = 256
",
                "attack 70: drain_ki is 256, it must be 0 to 255",
            ),
            (
                "hp_cost = -1
",
                "attack 70: hp_cost is -1, it must be 0 to 100",
            ),
        ] {
            assert_eq!(attack(extra).unwrap_err().to_string(), wanted);
        }
    }

    #[test]
    fn a_unit_rules_item_of_three_bytes_has_no_regeneration() {
        let items = compile(&android(
            "endless_ki = true
regenerates = 0
",
        ))
        .unwrap();
        assert_eq!(item(&items, Family::UnitRules, 105), [UNIT_ENDLESS_KI, NO_DROP, 0]);
        let items = compile(&android(
            "regenerates = 8
",
        ))
        .unwrap();
        assert_eq!(item(&items, Family::UnitRules, 105), [UNIT_REGENERATES, NO_DROP, 0, 8]);
        let items = compile(&android(
            "absorbs_ki = true
drop = 3
regenerates = 100
",
        ))
        .unwrap();
        let flags = UNIT_ABSORBS_KI | UNIT_REGENERATES;
        assert_eq!(item(&items, Family::UnitRules, 105), [flags, 3, 100, 100]);
        let error = compile(&android(
            "regenerates = 101
",
        ))
        .unwrap_err()
        .to_string();
        assert_eq!(error, "unit 105: regenerates is 101, it must be 0 to 100");
    }

    #[test]
    fn the_bp_an_absorber_gains_is_a_fifth_byte_that_moves_no_other() {
        const BOTH: u8 = UNIT_ABSORBS_KI | UNIT_ABSORBS_BP;
        let rules = |extra: &str| {
            let items = compile(&android(extra)).unwrap();
            items.into_iter().find(|i| i.family == Family::UnitRules).map(|i| i.bytes)
        };
        // The key left out, 0 and above 0, with each of the item's other parts.
        for (others, without, with) in [
            ("", vec![UNIT_ABSORBS_KI, NO_DROP, 0], vec![BOTH, NO_DROP, 0, 0, 20]),
            (
                "regenerates = 8\n",
                vec![UNIT_ABSORBS_KI | UNIT_REGENERATES, NO_DROP, 0, 8],
                vec![BOTH | UNIT_REGENERATES, NO_DROP, 0, 8, 20],
            ),
            (
                "drop = 44\ndrop_chance = 30\n",
                vec![UNIT_ABSORBS_KI, 44, 30],
                vec![BOTH, 44, 30, 0, 20],
            ),
            (
                "endless_ki = true\nregenerates = 8\ndrop = 44\ndrop_chance = 30\n",
                vec![UNIT_ABSORBS_KI | UNIT_ENDLESS_KI | UNIT_REGENERATES, 44, 30, 8],
                vec![BOTH | UNIT_ENDLESS_KI | UNIT_REGENERATES, 44, 30, 8, 20],
            ),
        ] {
            let row = |key: &str| rules(&format!("absorbs_ki = true\n{key}{others}"));
            assert_eq!(row(""), Some(without.clone()), "left out: {others}");
            assert_eq!(row("absorb_bp_percent = 0\n"), Some(without), "0: {others}");
            assert_eq!(row("absorb_bp_percent = 20\n"), Some(with), "20: {others}");
        }
        assert_eq!(rules("regenerates = 8\n"), Some(vec![UNIT_REGENERATES, NO_DROP, 0, 8]));
        assert_eq!(rules(""), None, "a unit with no rule has no item");
    }

    #[test]
    fn the_bp_an_absorber_gains_is_0_to_100_percent_and_goes_with_absorbs_ki() {
        for (extra, wanted) in [
            (
                "absorbs_ki = true\nabsorb_bp_percent = 101\n",
                "unit 105: absorb_bp_percent is 101, it must be 0 to 100",
            ),
            (
                "absorbs_ki = true\nabsorb_bp_percent = -1\n",
                "unit 105: absorb_bp_percent is -1, it must be 0 to 100",
            ),
            ("absorb_bp_percent = 20\n", "unit 105: `absorb_bp_percent` goes with `absorbs_ki`"),
            (
                "absorbs_ki = false\nabsorb_bp_percent = 20\n",
                "unit 105: `absorb_bp_percent` goes with `absorbs_ki`",
            ),
        ] {
            assert_eq!(compile(&android(extra)).unwrap_err().to_string(), wanted);
        }
        let items = compile(&android("absorbs_ki = true\nabsorb_bp_percent = 100\n")).unwrap();
        assert_eq!(item(&items, Family::UnitRules, 105)[UNIT_ABSORBS_BP_AT as usize], 100);
    }

    #[test]
    fn the_androids_rules_are_a_byte_of_flags_in_a_slot_of_their_own() {
        for (extra, flags) in [
            (
                "absorbs_ki = true
",
                UNIT_ABSORBS_KI,
            ),
            (
                "endless_ki = true
",
                UNIT_ENDLESS_KI,
            ),
            (
                "absorbs_ki = true
endless_ki = true
",
                UNIT_ABSORBS_KI | UNIT_ENDLESS_KI,
            ),
        ] {
            let items = compile(&android(extra)).unwrap();
            assert_eq!(item(&items, Family::UnitRules, 105), [flags, NO_DROP, 0], "{extra}");
            assert_eq!(
                item(&items, Family::Unit, 105).len(),
                UNIT_ITEM_LEN,
                "the row is as before"
            );
        }
    }

    #[test]
    fn a_units_drop_is_its_object_and_chance_after_the_rules_byte() {
        let items = compile(&android(
            "drop = 44
drop_chance = 30
",
        ))
        .unwrap();
        assert_eq!(item(&items, Family::UnitRules, 105), [0, 44, 30]);
        let items = compile(&android(
            "drop = 3
absorbs_ki = true
",
        ))
        .unwrap();
        assert_eq!(
            item(&items, Family::UnitRules, 105),
            [UNIT_ABSORBS_KI, 3, 100],
            "the chance is 100 when left out"
        );
        let items = compile(&android("")).unwrap();
        assert!(items.iter().all(|item| item.family != Family::UnitRules), "no drop, no rule");
    }

    #[test]
    fn a_drop_has_a_listed_object_and_a_chance_of_1_to_100() {
        for (extra, wanted) in [
            (
                "drop = 128
",
                "unit 105: drop is 128",
            ),
            (
                "drop = -1
",
                "unit 105: drop is -1",
            ),
            (
                "drop = 44
drop_chance = 0
",
                "unit 105: drop_chance is 0",
            ),
            (
                "drop = 44
drop_chance = 101
",
                "unit 105: drop_chance is 101",
            ),
            (
                "drop_chance = 50
",
                "`drop_chance` goes with `drop`",
            ),
        ] {
            let Err(error) = compile(&android(extra)) else { panic!("accepted {extra}") };
            assert!(error.to_string().contains(wanted), "{extra}: {error}");
        }
    }

    #[test]
    fn a_commands_only_unit_takes_no_drop() {
        let text = "[[unit]]
id = 4
commands_only = true
drop = 44
                    [[unit.command]]
id = 0
attr = 16
factor = 4
";
        let Err(error) = compile(text) else { panic!("accepted a drop") };
        assert!(error.to_string().contains("drop"), "{error}");
    }

    /// A keepsake: no use, cannot be dropped, with the given extra lines.
    fn cape(extra: &str) -> String {
        format!(
            "[[object]]
id = 45
name = \"Cape\"
attributes = 0x04
price = 10
             help = [\"Heavy.\"]
portrait = \"art/cape.png\"
effect_like = 16
{extra}"
        )
    }

    #[test]
    fn a_weighted_object_has_its_numbers_after_its_name() {
        let items = compile(&cape(
            "exp_bonus = 50
slow = 40
wearer = 3
",
        ))
        .unwrap();
        let mut row = vec![0x04, 10, 16, 0, 4];
        row.extend(tiles("Cape"));
        row.extend([50, 40, 3]);
        assert_eq!(item(&items, Family::Object, 45), row);
        let both = compile(&cape(
            "exp_bonus = 50
",
        ))
        .unwrap();
        let bytes = item(&both, Family::Object, 45);
        assert_eq!(bytes[bytes.len() - 3..], [50, 0, NO_WEARER], "no wearer: the whole party");
        let plain = compile(&cape("")).unwrap();
        let bytes = item(&plain, Family::Object, 45);
        assert_eq!(bytes[bytes.len() - 3..], [0, 0, NO_WEARER], "an ordinary row weighs nothing");
        assert_eq!(bytes.len(), 5 + 4 + OBJECT_WEIGHT_LEN, "the numbers follow the name");
        let rows = objects(&cape(
            "slow = 20
",
        ))
        .unwrap();
        assert_eq!(rows[0].slow, Some(20));
        assert_eq!(rows[0].exp_bonus, None);
    }

    #[test]
    fn a_weighted_objects_numbers_have_their_ranges() {
        for (extra, wanted) in [
            (
                "exp_bonus = 0
",
                "object 45: exp_bonus is 0",
            ),
            (
                "exp_bonus = 256
",
                "object 45: exp_bonus is 256",
            ),
            (
                "slow = 0
",
                "object 45: slow is 0",
            ),
            (
                "slow = 101
",
                "object 45: slow is 101",
            ),
            (
                "exp_bonus = 5
wearer = 12
",
                "object 45: wearer is 12",
            ),
            (
                "wearer = 3
",
                "`wearer` goes with `exp_bonus` or `slow`",
            ),
        ] {
            let Err(error) = compile(&cape(extra)) else { panic!("accepted {extra}") };
            assert!(error.to_string().contains(wanted), "{extra}: {error}");
        }
    }

    #[test]
    fn a_unit_without_a_rule_has_no_slot_of_rules() {
        let plain = compile(&android("")).unwrap();
        assert!(plain.iter().all(|item| item.family != Family::UnitRules));
        let off = compile(&android(
            "absorbs_ki = false
endless_ki = false
",
        ))
        .unwrap();
        assert_eq!(off, plain, "false is the same as left out");
    }

    #[test]
    fn a_commands_only_unit_takes_no_rule() {
        for key in ["absorbs_ki = true", "endless_ki = true", "absorb_bp_percent = 20"] {
            let text = format!(
                "[[unit]]
id = 4
commands_only = true
{key}
                 [[unit.command]]
id = 0
attr = 16
factor = 4
"
            );
            let Err(error) = compile(&text) else { panic!("accepted {key}") };
            let name = key.split(' ').next().unwrap();
            assert!(error.to_string().contains(name), "{error}");
        }
    }

    /// A unit `id` with the stats of [`android`] and `extra` keys.
    fn form_unit(id: u16, extra: &str) -> String {
        android(extra).replacen("id = 105", &format!("id = {id}"), 1)
    }

    #[test]
    fn a_next_form_is_an_item_of_its_own_with_its_floor_its_flags_and_its_line() {
        let text = form_unit(
            105,
            "next_form = 106
form_at = 50
",
        ) + &form_unit(106, "");
        let items = compile(&text).unwrap();
        assert_eq!(item(&items, Family::UnitForm, 105), [106, 50, 0, 0, 0]);
        assert!(items.iter().all(|i| i.family != Family::UnitRules), "no other rule");
        assert_eq!(item(&items, Family::Unit, 105).len(), UNIT_ITEM_LEN, "the row is as before");
        let text = form_unit(
            105,
            "next_form = 106
form_skippable = true
form_line = 400
",
        ) + &form_unit(106, "");
        let items = compile(&text).unwrap();
        let [low, high] = 400_u16.to_le_bytes();
        assert_eq!(
            item(&items, Family::UnitForm, 105),
            [106, 0, FORM_SKIPPABLE | FORM_LINE, low, high]
        );
        // An original unit is a next form without a row of the file; the floor's ends are 0 and 99.
        for (extra, at) in [
            (
                "form_at = 0
",
                0,
            ),
            (
                "form_at = 99
",
                99,
            ),
            ("", 0),
        ] {
            let items = compile(&form_unit(
                105,
                &format!(
                    "next_form = 4
{extra}"
                ),
            ))
            .unwrap();
            assert_eq!(item(&items, Family::UnitForm, 105), [4, at, 0, 0, 0], "{extra}");
        }
        let plain = compile(&form_unit(105, "")).unwrap();
        assert!(plain.iter().all(|i| i.family != Family::UnitForm), "no next form, no item");
    }

    #[test]
    fn a_next_form_out_of_range_or_alone_is_refused() {
        for (extra, wanted) in [
            (
                "next_form = 4
form_at = 100
",
                "unit 105: form_at is 100, it must be 0 to 99",
            ),
            (
                "next_form = 4
form_at = -1
",
                "unit 105: form_at is -1, it must be 0 to 99",
            ),
            (
                "next_form = 255
",
                "unit 105: next_form is 255, it must be 0 to 254",
            ),
            (
                "next_form = 105
",
                "unit 105: its `next_form` is itself",
            ),
            (
                "next_form = 4
form_line = 367
",
                "unit 105: form_line is 367, it must be 368 to 16383",
            ),
            (
                "form_at = 50
",
                "unit 105: `form_at` goes with `next_form`",
            ),
            (
                "form_skippable = true
",
                "unit 105: `form_skippable` goes with `next_form`",
            ),
            (
                "form_line = 400
",
                "unit 105: `form_line` goes with `next_form`",
            ),
        ] {
            let error = compile(&form_unit(105, extra)).unwrap_err().to_string();
            assert_eq!(error, wanted, "{extra}");
        }
        let error = compile(&form_unit(
            53,
            "next_form = 4
",
        ))
        .unwrap_err()
        .to_string();
        assert!(error.starts_with("unit 53 withdraws"), "{error}");
        let error = compile(
            "[[unit]]
id = 4
commands_only = true
next_form = 5
[[unit.command]]
id = 0
attr = 16
factor = 8
",
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("`next_form`"), "{error}");
    }

    #[test]
    fn a_next_form_that_is_no_unit_or_a_chain_that_comes_back_is_refused() {
        let error = compile(&form_unit(
            105,
            "next_form = 107
",
        ))
        .unwrap_err()
        .to_string();
        assert!(error.starts_with("unit 105: its `next_form` 107 is not a unit"), "{error}");
        // A chain of three is allowed, and so is a weaker form.
        let chain = form_unit(
            105,
            "next_form = 106
",
        ) + &form_unit(
            106,
            "next_form = 107
form_at = 30
",
        ) + &form_unit(
            107,
            "next_form = 4
",
        );
        assert!(compile(&chain).is_ok());
        let looped = form_unit(
            105,
            "next_form = 106
",
        ) + &form_unit(
            106,
            "next_form = 107
",
        ) + &form_unit(
            107,
            "next_form = 105
",
        );
        let error = compile(&looped).unwrap_err().to_string();
        assert_eq!(
            error,
            "unit 105: its next forms come back to unit 105 (105 -> 106 -> 107 -> 105): such a unit would never fall"
        );
        let two = form_unit(
            105,
            "next_form = 106
",
        ) + &form_unit(
            106,
            "next_form = 105
",
        );
        assert!(compile(&two).unwrap_err().to_string().contains("would never fall"));
    }
}
