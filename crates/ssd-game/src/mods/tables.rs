//! The data tables of the packs (M10, Task 7; `docs/re/data/tables.md`, rows 6, 7, 9 to 17): the redirectors that give the
//! game a pack's unit rows, names and command lists, attacks, encounter groups and character levels, at the addresses the
//! game reads them from. Each declines for an id without an overlay (`ssd_mod::find`), so a run without the tables is the
//! original's. Every key is a `Patch`: it never calls the original and costs nothing of its own (see [`super`]).
//!
//! The layouts are `ssd_mod::tables`': a unit is its 14-byte row and its sprite byte, an attack its KI cost, its animation's
//! original attack and its name, a level row 11 bytes, a level cap one byte.
//!
//! **Keys and the state each reads.** M and X are from the traces of `.work/re` where a key ran in them (`03:8769`, `01:BC5E`,
//! `03:870E`, `03:87D0`, `05:AB14`, `01:F630`, `01:F7DF`, `01:F6B5`, `00:8A3F`, `03:84FB`), else from the listing (`00:8AD5`,
//! `03:BD53`, `03:847A`). D is `0000` and DBR `00` at every key the traces ran:
//! - `03:8769` (M16 X16): the command list. `03:8752` wrote the unit's list pointer to `$1A..$1C`; the wrapper writes the
//!   pack's list there and in A.
//! - `01:BC5E` (M16 X16): the unit's name. `$00..$02` hold the name pointer and `Y` is 2 x the unit id.
//! - `05:C083`, `05:BE7A`, `05:BEE2`, `05:BF31` (M8 X16, from the listing): the unit in A before a read of the battle's
//!   picture table `1E:CB06` (a unit's palette and pose set, units 0 to 104), at the load of a side's picture (`05:C07B`)
//!   and at the three calls of `05:BEAB`. A unit that borrows a sprite is read as its `sprite_like`, on either side.
//! - `03:870E` (M16 X16): the attack's name. `Y` is 2 x the attack id (`0` is looked up as `$44`, before the key).
//! - `03:87D0` (M8 X16): an attack's KI cost; `X` is the command id.
//! - `05:AB14` (M8 X16): an attack's animation (`1D:8E3A`); `X` is the command id.
//! - `05:88AE` (M8 X16, from the listing): the command id in A, not 0, about to be turned into the script of its action
//!   (`+ $1F`). A pack's attack acts as the attack it borrows from; one like the plain blow goes to `05:88BF`, as the
//!   plain blow does. Past the original's ids the scripts are those of other events: the battle never goes on.
//! - `05:BDB8` (M8 X16, from the listing): the `TAX` of the command id about to index the commands' flags (`1D:8FAB`). A
//!   pack's attack has the flags of the attack it borrows from.
//! - `01:F630` (M8 X16): the battle sprite of an enemy: the pose set of `01:FCA7[unit]`, the unit's `sprite_like` for a unit that
//!   borrows one.
//! - `01:FA32` (M16 X16): the anchor word of an enemy's picture in the position setup of the enemy slots below `$60`
//!   (`01:FA1A`): the word of `01:FD79[unit]` that `01:FA2E` loads. A unit that borrows a sprite takes its `sprite_like`'s
//!   word, as it takes the pose set. `X` is 2 x the unit id doubled in 8 bits (`01:FA2A`), so the unit is read from the
//!   record at `Y` (`+01`): a unit from 128 up would otherwise be anchored as the unit 128 below it.
//! - `01:FBD7` (M8 X16): the picture source of an enemy in the draw of the enemy slots below `$60` (`01:FBB0`): the byte of
//!   `01:FD10[unit]` that `01:FBD3` loads, before the `PHA` that keeps it. A unit that borrows a sprite takes its
//!   `sprite_like`'s source, as it takes the pose set. `X` is the unit id.
//! - `01:F99B` (M16 X16): the piece list of an enemy's picture, in the sprite staging of the enemy slots below `$60` (`01:F4B6`,
//!   which calls `01:F983` with `Y` the slot's offset): the pointer of `02:A597[unit]` that `01:F999` loads. A unit that borrows
//!   a sprite takes its `sprite_like`'s pointer, as it takes the pose set.
//! - `01:F9CC`, `01:F9EA` (M8 then M16, X16, from the listing) and `01:FA60` (M8 X16): the same three reads for the enemies
//!   of the slots from `$60` up (the fourth and fifth, drawn on a background layer): the picture source (`01:F9C8`, `X` the
//!   unit id), the anchor word (`01:F9E6`, `X` 2 x the unit id) and the pose set (`01:FA5C`, `X` the unit id).
//! - `05:8FFC`, `05:A01A`, `05:A020`, `05:B0C1`, `05:B0FC` (M8 X16, from the listing): the stores of a fighter's unit as the
//!   unit a side record is drawn as (`+20`, `$1420` and `$1460`). A unit that borrows a sprite is stored as its
//!   `sprite_like`: the battle's actions choose a fighter's animations by `+20` in many routines (`05:95D1`, `05:B56E` to
//!   `05:B5AA`, `05:C341` and more), which know the original's units only. `+01` keeps the unit's own id.
//! - `03:8F1B` (M8 X16, from the listing): the unit in A, about to index the enemies' move patterns (`03:903D`, a byte per
//!   unit, 105 of them). A new unit has no pattern of the original: it uses the moves of its command list in turn, the
//!   plain attack first and the blank lines left out, by the turn counter in `$10` ([`move_pattern_wrapper`]). An enemy of
//!   a group with `normal_attacks` (`$0EA3`) uses slot 0 alone, and no special move of a card (`03:89F2`).
//! - `03:89F2` (M8 X16, from the listing): the unit in A, about to choose the special move a card of value 5 gives, by a
//!   jump table of the original's units (`03:8A11`), for an enemy or a party member. A new unit has none: A is `$FF`, and
//!   the routine returns.
//! - `05:9F50` (M8 X16, from the listing): the unit in A, about to index a table of four bits a unit (`0D:8269`) that an
//!   action reads. A unit that borrows a sprite is looked up as its `sprite_like`.
//! - `05:B573`, `05:B587` (M8 X16, from the listing): the `AND #$7F` of the unit in A, before the `TAX` that indexes the
//!   units' kinds (`0D:8200`, 105 of them), which an action chooses its animations by (`lookup_id_category` and its
//!   neighbour `05:B582`). A unit that borrows a sprite has the kind of its `sprite_like`. The key is the mask and not the
//!   `TAX`: the mask would turn a unit from 128 up into the unit 128 below it.
//! - `05:B2BE` (M8 X16, from the listing): the `TAX` of the unit about to index one more table of a byte a unit, 105 of
//!   them, that an action reads (`0D:8370`), and `05:85E3`, the `AND #$7F` of side B's unit (`$1441`) before `05:BC5B`
//!   indexes another (`0D:83D9`, whose nibble picks the routine `05:BC82` jumps to). A unit that borrows a sprite is looked
//!   up as its `sprite_like`; at `05:85E3` the whole id is still in A.
//! - `01:F4F5` (M8 X16, from the listing): the `STA $00` of the unit of an enemy in the slots from `$60` up, whose piece
//!   list `00:9D2A` then reads from `02:A597` by `$00`. A unit that borrows a sprite is given its `sprite_like`.
//! - `05:C353` (M16 X16, from the listing): the `ADC #$FD79` of `05:C341`, which points at the anchor word of the unit a side
//!   record is drawn as (`+20`) during an action; A is 2 x the unit id. A unit that borrows a sprite is given 2 x its
//!   `sprite_like`.
//! - `01:F596` (M8 X16): the unit id of a live enemy slot in the list the battle's tile staging reads (`01:F586`, then `05:BE54`):
//!   the `STA $7F:0000,X` that stores it. A unit that borrows a sprite is listed as its `sprite_like`. `Y` is the slot's offset.
//! - `01:F7DF` (M8 X16): the end of each enemy slot of `01:F719` (the record is complete, and the slot's BP sign is drawn):
//!   the pack unit's row is copied into the record the way the original copies it. The exit `01:F7F1` cannot do it: the sign
//!   is drawn per slot, and only this tail sees each slot's seed.
//! - `00:8AD5` (M8 X16): the RTL after the override of a character 8 to 10's stats from unit row `id + 26` (`00:8A69`).
//!   A slot a chapter casts leaves the override before it writes anything (`super::cast`), so it never gets here.
//! - `03:BD53` (M8 X16): the RTL after `03:BCF2` built a party record from the unit its `+01` names.
//! - `01:F6B5` (M8 X16): a group's slot byte in `01:F692`'s loop; `X` is 5 x the group plus the slot.
//! - `00:8A3F` (M16 X16): the level row's pointer in `00:8A28`; `Y` is the record's offset.
//! - `03:84EB` (M16 X16): the level row's pointer in the level-up check's own copy of that load (`03:84D4`, called by
//!   `03:84A5`); `Y` is the record's offset, as at `00:8A3F`.
//! - `03:84FB` (M8 X16): a character's level cap in `03:84EE`; `X` is the character id.
//! - `03:847A` (M8 X16): the level cap at the `PLX` of `03:841E`'s level-up path; `X` is the character id.
//!
//! - `05:B152` (M8 X16, from the listing): the pick of a battle's drops, from a table of four bytes a group (`1D:934E`,
//!   the original's 112 groups). The routine has set the three drops to none: for a new group (`$0EA3` from 112 up) it
//!   adds what its pack units drop and its loot (`drops`) and returns (`05:B19C`). A drop's message in a scene's battle would also lose the battle command's place in the script.
//!
//! - `01:E896` (M8 X16, from the listing): the `TAX` of 2 x the unit of the enemy the scouter reads (`01:E88F`, `Y` the
//!   enemy's offset), doubled in 8 bits, before the word that places the reading (`01:E918`, `01:E9BE` from slot `$60` up;
//!   tables of the original's units). A pack unit that borrows a sprite is placed as its `sprite_like`; the unit is read
//!   from the record, since the doubling loses bit 7 of a unit from 128 up.
//!
//! The other readers of a unit's row by its id (from the listing; a pack unit's row is read in place of what they loaded):
//! - `06:E917` (M8 X16): the battle's start (`06:E8EE`) has copied the defence factor and the class of the unit of the party
//!   record at `Y` into it.
//! - `01:C115` (M8 X16): the RTL of the class refresh `01:C0FD`, the record at `Y`.
//! - `01:C0D2` (M8 X16): the status window's card of the party record at `Y`, about to draw the picture `$20 + +1B`. There
//!   are pictures for the classes 0 to 6 only, and a record made for a chapter holds the member's place in the party there:
//!   a record whose byte is not a class is given its unit's first (the original, which always has a class, is unchanged).
//! - `03:867A` and `03:B25F` (M8 X16): the RTL after a routine copied the defence factor of the unit of a record into the
//!   record at `Y` (`03:8660`, `03:B248`).
//! - `05:94C8` (M8 X16): `05:94A1` (the pick of a card for the unit in A) has loaded the class in A, before it keeps it in
//!   `$05`; `X` is 14 x the unit id. The routine has stored the card pick's weights of that id in `$03` too (the word
//!   `0D:829E + 2 x unit`, read from `05:94D0` on): a table of the original's 105 units, so a pack unit from 105 up takes the
//!   word of its `sprite_like`.
//! - `1D:8C54` (M16 X16) and `1D:8C60` (M8 X16): the reward of a defeated enemy (`1D:8C33`) has loaded the low word of its EXP
//!   in A, and, after it added that word, the high byte, which it is about to add (the carry of the low add is untouched).
//!   `X` is 14 x the unit id at both.
//!
//! The level cap of the promotion (`03:8600`, which reads `03:850E` too) is not redirected: it is outside the level-100 path.

use super::redirect::overlay;
use ssd_mod::Family;
use ssd_mod::tables::{
    ATTACK_NAME_AT, GROUP_NORMAL_ATTACKS, NO_SPRITE, UNIT_ITEM_LEN, UNIT_SPRITE_AT,
};
use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, ReturnKind};

/// `03:8769`: the `SEP #$20` after `03:8752` stored the command list's pointer (`$1A..$1B`, bank `$1C`).
pub(super) const COMMAND_LIST_KEY: u32 = 0x03_8769;
/// `01:BC5E`: the `STA $00` after the unit name's pointer is loaded (`LDA [$00],Y` at `01:BC5C`).
pub(super) const UNIT_NAME_KEY: u32 = 0x01_BC5E;
/// `01:F7DF`: the `REP #$20` after the enemy slot's record is written (the slot's offset is in `Y`).
pub(super) const ENEMY_STATS_KEY: u32 = 0x01_F7DF;
/// `00:8AD5`: the `RTL` of `00:8A69`, after the override writes the character's stats.
pub(super) const CHARACTER_STATS_KEY: u32 = 0x00_8AD5;
/// `03:BD53`: the `RTL` of `03:BCF2`, after the party record is built.
pub(super) const PARTY_STATS_KEY: u32 = 0x03_BD53;
/// `01:F630`: the `ASL A` after the sprite table's byte of the enemy's unit is loaded (`01:F62C`).
pub(super) const SPRITE_KEY: u32 = 0x01_F630;
/// `01:FA32`: the `SEC` after the anchor word of an enemy's picture is loaded (`LDA $01FD79,X` at `01:FA2E`, in the setup of the
/// enemy slots below `$60`, `01:FA1A`).
pub(super) const UNIT_ANCHOR_KEY: u32 = 0x01_FA32;
/// `01:FBD7`: the `PHA` after the picture source of an enemy's unit is loaded (`LDA $01FD10,X` at `01:FBD3`, in the draw of the
/// enemy slots below `$60`, `01:FBB0`).
pub(super) const UNIT_SOURCE_KEY: u32 = 0x01_FBD7;
/// `01:F9CC`, `01:F9EA`, `01:FA60`: the instructions after the loads of the picture source, the anchor word and the pose set
/// of an enemy in the slots from `$60` up.
pub(super) const BACK_SOURCE_KEY: u32 = 0x01_F9CC;
pub(super) const BACK_ANCHOR_KEY: u32 = 0x01_F9EA;
pub(super) const BACK_SPRITE_KEY: u32 = 0x01_FA60;
/// The stores of a fighter's unit as the unit a side record is drawn as (`+20`): the party side's at a turn's change, both
/// sides' at a battle's step, and each side's again where an attack sets them.
pub(super) const DRAWN_AS_KEYS: [u32; 5] = [0x05_8FFC, 0x05_A01A, 0x05_A020, 0x05_B0C1, 0x05_B0FC];
/// `03:8F1B`: the `TAX` of the unit whose move pattern `03:8F15` reads, and `03:8F4D`, its store of the slot chosen.
pub(super) const MOVE_PATTERN_KEY: u32 = 0x03_8F1B;
const MOVE_CHOSEN: u32 = 0x03_8F4D;
/// `03:89F2`: the `JSL $038A08` that chooses a unit's special move, and `03:8A07`, the routine's `RTL`.
pub(super) const SPECIAL_MOVE_KEY: u32 = 0x03_89F2;
const SPECIAL_MOVE_DONE: u32 = 0x03_8A07;
/// A blank line of a command list, and no special move.
const NO_MOVE: u8 = 0xFF;
/// `05:9F50`: the `LSR A` of the unit whose four bits of `0D:8269` an action reads.
pub(super) const ACTION_BITS_KEY: u32 = 0x05_9F50;
/// `05:B573`, `05:B587`: the `AND #$7F` of the unit whose kind (`0D:8200`) an action reads, before its `TAX`.
pub(super) const KIND_KEYS: [u32; 2] = [0x05_B573, 0x05_B587];
/// `05:B2BE`: the `TAX` of the unit whose byte of `0D:8370` an action reads; `05:85E3`: the `AND #$7F` of the unit whose
/// byte of `0D:83D9` `05:BC5B` reads.
pub(super) const ACTION_BYTE_KEYS: [u32; 2] = [0x05_B2BE, 0x05_85E3];
/// `01:E896`: the `TAX` of 2 x the unit of the enemy the scouter reads (`01:E88F`, `Y` the enemy's offset), doubled in 8 bits,
/// about to index the words that place the reading (`01:E918`, and `01:E9BE` for the slots from `$60` up).
pub(super) const SCOUTER_PLACE_KEY: u32 = 0x01_E896;
/// `05:B152`: the `LDA $2F` that begins the pick of a battle's drops, and `05:B19C`, the routine's `RTL`.
pub(super) const DROPS_KEY: u32 = 0x05_B152;
const DROPS_DONE: u32 = 0x05_B19C;
/// `$0EA3`: the encounter group of the battle.
const BATTLE_GROUP: u32 = 0x7E_0EA3;
/// The groups of the original's tables: a group from here up is a pack's new one.
const ORIGINAL_GROUPS: u8 = 112;
/// `01:F4F5`: the `STA $00` of the unit whose piece list `00:9D2A` reads for an enemy in the slots from `$60` up.
pub(super) const BACK_PIECES_KEY: u32 = 0x01_F4F5;
/// `05:C353`: the `ADC #$FD79` that turns 2 x the unit a side record is drawn as into the address of its anchor word.
pub(super) const SIDE_ANCHOR_KEY: u32 = 0x05_C353;
/// `01:F99B`: the `STA $00` after the piece list's pointer of an enemy's unit is loaded (`LDA [$00]` at `01:F999`, in `01:F983`,
/// which the battle's sprite staging calls with `Y` the enemy slot's offset).
pub(super) const UNIT_PIECES_KEY: u32 = 0x01_F99B;
/// `01:F596`: the `STA $7F:0000,X` of an enemy slot's unit id, in the list the battle's tile staging reads (`01:F586`, `05:BE54`).
pub(super) const UNIT_STAGING_KEY: u32 = 0x01_F596;
/// `05:C083`: the `AND #$7F` after `05:C07B` loaded the unit a side record is drawn as (`+20`), before it reads the
/// unit's palette and pose set in `1E:CB06`.
pub(super) const SIDE_PICTURE_KEY: u32 = 0x05_C083;
/// The three calls of `05:BEAB`, which reads the same table for the unit in A: for an entry of the staging list
/// (`05:BE7A`) and for the unit a side record is drawn as (`05:BEE2`, `05:BF31`). The routine itself is a Rust one, so
/// the unit is replaced in front of its calls.
pub(super) const POSE_STAGED_KEY: u32 = 0x05_BE7A;
pub(super) const POSE_GRAPHICS_KEY: u32 = 0x05_BEE2;
pub(super) const POSE_LAYOUT_KEY: u32 = 0x05_BF31;
/// `03:870E`: the `STA $00` after the attack name's pointer is loaded (`LDA [$00],Y` at `03:870C`).
pub(super) const ATTACK_NAME_KEY: u32 = 0x03_870E;
/// `03:87D0`: the `STA $00` after the KI cost is loaded (`LDA $03884B,X` at `03:87CC`).
pub(super) const ATTACK_KI_KEY: u32 = 0x03_87D0;
/// `05:AB14`: the `STA $14E0` after the animation is loaded (`LDA $1D8E3A,X` at `05:AB10`).
pub(super) const ATTACK_ANIMATION_KEY: u32 = 0x05_AB14;
/// `05:88AE`: the `CLC` before a command id becomes the script of its action, and `05:88BF`, where `05:88AC` sends the
/// plain blow.
pub(super) const ACTION_SCRIPT_KEY: u32 = 0x05_88AE;
const NO_ACTION_SCRIPT: u32 = 0x05_88BF;
/// `05:BDB8`: the `TAX` of the command id whose flags (`1D:8FAB`) an action reads.
pub(super) const ATTACK_FLAGS_KEY: u32 = 0x05_BDB8;
/// `05:AB40`: where `05:AB0D` sends the plain blow, past the effect's load and store.
const NO_EFFECT: u32 = 0x05_AB40;
/// `01:F6B5`: the `CMP #$FF` after a group's slot byte is loaded (`LDA $02BF0B,X` at `01:F6B1`).
pub(super) const GROUP_KEY: u32 = 0x01_F6B5;
/// `00:8A3F`: the `TYA` after `00:8A28` stored the level row's pointer in `$00..$02`.
pub(super) const LEVEL_ROW_KEY: u32 = 0x00_8A3F;
/// `03:84EB`: the `SEP #$20` after `03:84D4` stored the level row's pointer in `$00..$02` for the level-up check (`03:84A5`,
/// which reads the EXP threshold of the next level from the row at `Y`). The same pointer as [`LEVEL_ROW_KEY`], read by another
/// routine: without this key the check reads the original's rows, so a character can never level past 48.
pub(super) const LEVEL_THRESHOLD_KEY: u32 = 0x03_84EB;
/// `03:84FB`: the `BEQ` after the cap is loaded (`LDA $03850E,X` at `03:84F7`).
pub(super) const CAP_KEY: u32 = 0x03_84FB;
/// `03:847A`: the `PLX` after the cap is loaded (`LDA $03850E,X` at `03:8476`).
pub(super) const CAP_CHECK_KEY: u32 = 0x03_847A;
/// `06:E917`: the `LDA $0B01,Y` after the battle's start copied the unit's defence factor and class into the record at `Y`.
pub(super) const CLASS_START_KEY: u32 = 0x06_E917;
/// `05:94C8`: the `STA $05` after `05:94A1` loaded the class of the unit in A (`LDA $02B214,X` at `05:94C4`).
pub(super) const CLASS_CARD_KEY: u32 = 0x05_94C8;
/// `01:C115`: the `RTL` of `01:C0FD`, which copies the class of a record's unit into the record.
pub(super) const CLASS_REFRESH_KEY: u32 = 0x01_C115;
/// `01:C0D2`: the `LDA #$00` before the status window loads the class of the party record at `Y` (`LDA $0B1B,Y` at
/// `01:C0D5`).
pub(super) const CLASS_DRAW_KEY: u32 = 0x01_C0D2;
/// The card classes the game has pictures for.
const CLASSES: u8 = 7;
/// `02:B214`: the unit rows of the original, 14 bytes each.
const UNIT_ROWS: u32 = 0x02_B214;
const UNIT_ROW: u32 = 14;
/// `03:867A`: the `RTL` after `03:8660` copied the defence factor of a record's unit into the record.
pub(super) const DEFENCE_LEVEL_KEY: u32 = 0x03_867A;
/// `03:B25F`: the `RTL` after `03:B248` copied the defence factor of a record's unit into the record.
pub(super) const DEFENCE_JOIN_KEY: u32 = 0x03_B25F;
/// `1D:8C54`: the `CLC` after `1D:8C33` loaded the low word of a defeated enemy's EXP (`LDA $02B21F,X` at `1D:8C4F`).
pub(super) const EXP_LOW_KEY: u32 = 0x1D_8C54;
/// `1D:8C60`: the `ADC $14F5` after `1D:8C33` loaded the high byte of that EXP (`LDA $02B221,X` at `1D:8C5C`).
pub(super) const EXP_HIGH_KEY: u32 = 0x1D_8C60;

/// The units of the original's tables: a unit id from here up is a pack's new unit.
const ORIGINAL_UNITS: u16 = 105;
/// `0D:829E`: a word per unit id, the weights `05:94A1` picks a card for the unit by; it leaves them in `$03`.
const CARD_WEIGHTS: u32 = 0x0D_829E;
/// `01:FCA7`: a byte per unit id, which `01:F62C` reads for the battle sprite of the enemy.
const SPRITE_TABLE: u32 = 0x01_FCA7;
/// `01:FD79`: a word per unit id, the anchor of its battle picture (`01:FA2E` loads it for the position setup of the enemy slots
/// below `$60`; the draw of the slots above takes it too).
const ANCHOR_TABLE: u32 = 0x01_FD79;
/// `01:FD10`: a byte per unit id, the picture source of an enemy's draw (`01:FBD3`, and `01:F9C8` for the slots above `$60`).
const SOURCE_TABLE: u32 = 0x01_FD10;
/// `02:A597`: a word per unit id, the pointer of the unit's piece list in bank `$02` (`01:F983`).
const PIECES_TABLE: u32 = 0x02_A597;
/// `01:F7F2`: the eight words the BP of an enemy is corrected by (`01:F7F2 + 2 x (divisor & 7)`, `01:F79E`).
const BP_CORRECTION: u32 = 0x01_F7F2;
/// `1D:8E3A`: the effect and animation byte of each attack (`05:AB10`).
const ANIMATION_TABLE: u32 = 0x1D_8E3A;
/// `$7E:0E00`: the enemy records, five of 32 bytes (`01:F719`); `$7E:0E01 + Y` is the unit id of a slot.
const ENEMY_RECORDS: u16 = 0x0E00;
/// `$7E:0B00`: the party records, nine of 32 bytes; `+01` is the unit id, `+1C` the character id (`00:8A69`, `03:BCF2`).
const PARTY_RECORDS: u16 = 0x0B00;
/// `$7E:0EA3`: the encounter group index of the battle (`01:F692`).
const GROUP_INDEX: u16 = 0x0EA3;
/// `$7E:002F`: the seed of the battle's random draws (`rng_seed_a`), read after `01:F719`'s draw of a slot.
const RNG_SEED: u16 = 0x2F;
/// The offset of the BP in a unit row (bytes 4 to 6, 24 bits).
const ROW_BP: usize = 4;
/// The offsets of the class, the defence factor and the EXP (24 bits) in a unit row.
const ROW_CLASS: u32 = 0;
const ROW_DEFENCE: u32 = 9;
const ROW_EXP: u32 = 11;
/// The length of the original's unit rows: the `X` of a reader is 14 x the unit id.
const UNIT_ROW_LEN: u16 = 14;
/// The offsets of the defence factor and the class in a party record.
const RECORD_DEFENCE: u16 = 0x17;
const RECORD_CLASS: u16 = 0x1B;

/// The hook entries of the data tables, in Rust mode's place among the redirectors: all `Patch`.
pub(super) fn hook_entries() -> Vec<HookEntry> {
    let patch = |name: &str, key: u32, func: ssd_oracle::RoutineFn| HookEntry {
        name: name.to_owned(),
        key,
        mode: HookMode::Patch,
        action: HookAction::Routine { func, ret: ReturnKind::Rtl },
        entry_m8: None,
        entry_x8: None,
        flags_mask: 0,
        verify_sample: 1,
        cycles: Some(0),
        bound: None,
        budget_frames: None,
    };
    vec![
        patch("mod_command_list", COMMAND_LIST_KEY, command_list_wrapper),
        patch("mod_unit_name", UNIT_NAME_KEY, unit_name_wrapper),
        patch("mod_enemy_stats", ENEMY_STATS_KEY, enemy_stats_wrapper),
        patch("mod_character_stats", CHARACTER_STATS_KEY, character_stats_wrapper),
        patch("mod_party_stats", PARTY_STATS_KEY, party_stats_wrapper),
        patch("mod_unit_sprite", SPRITE_KEY, sprite_wrapper::<SPRITE_KEY>),
        patch("mod_unit_anchor", UNIT_ANCHOR_KEY, unit_anchor_wrapper::<UNIT_ANCHOR_KEY>),
        patch("mod_unit_source", UNIT_SOURCE_KEY, unit_source_wrapper::<UNIT_SOURCE_KEY>),
        patch("mod_back_sprite", BACK_SPRITE_KEY, sprite_wrapper::<BACK_SPRITE_KEY>),
        patch("mod_back_anchor", BACK_ANCHOR_KEY, unit_anchor_wrapper::<BACK_ANCHOR_KEY>),
        patch("mod_back_source", BACK_SOURCE_KEY, unit_source_wrapper::<BACK_SOURCE_KEY>),
        patch("mod_back_pieces", BACK_PIECES_KEY, picture_wrapper::<BACK_PIECES_KEY>),
        patch("mod_move_pattern", MOVE_PATTERN_KEY, move_pattern_wrapper),
        patch("mod_special_move", SPECIAL_MOVE_KEY, special_move_wrapper),
        patch("mod_action_bits", ACTION_BITS_KEY, picture_wrapper::<ACTION_BITS_KEY>),
        patch("mod_kind", KIND_KEYS[0], picture_wrapper::<0x05_B573>),
        patch("mod_kind_flag", KIND_KEYS[1], picture_wrapper::<0x05_B587>),
        patch("mod_action_byte", ACTION_BYTE_KEYS[0], picture_wrapper::<0x05_B2BE>),
        patch("mod_action_jump", ACTION_BYTE_KEYS[1], picture_wrapper::<0x05_85E3>),
        patch("mod_group_drops", DROPS_KEY, drops_wrapper),
        patch("mod_side_anchor", SIDE_ANCHOR_KEY, side_anchor_wrapper),
        patch("mod_drawn_turn", DRAWN_AS_KEYS[0], picture_wrapper::<0x05_8FFC>),
        patch("mod_drawn_party", DRAWN_AS_KEYS[1], picture_wrapper::<0x05_A01A>),
        patch("mod_drawn_enemy", DRAWN_AS_KEYS[2], picture_wrapper::<0x05_A020>),
        patch("mod_drawn_actor", DRAWN_AS_KEYS[3], picture_wrapper::<0x05_B0C1>),
        patch("mod_drawn_target", DRAWN_AS_KEYS[4], picture_wrapper::<0x05_B0FC>),
        patch("mod_unit_pieces", UNIT_PIECES_KEY, unit_pieces_wrapper),
        patch("mod_unit_staging", UNIT_STAGING_KEY, unit_staging_wrapper),
        patch("mod_side_picture", SIDE_PICTURE_KEY, picture_wrapper::<SIDE_PICTURE_KEY>),
        patch("mod_pose_staged", POSE_STAGED_KEY, picture_wrapper::<POSE_STAGED_KEY>),
        patch("mod_pose_graphics", POSE_GRAPHICS_KEY, picture_wrapper::<POSE_GRAPHICS_KEY>),
        patch("mod_pose_layout", POSE_LAYOUT_KEY, picture_wrapper::<POSE_LAYOUT_KEY>),
        patch("mod_attack_name", ATTACK_NAME_KEY, attack_name_wrapper),
        patch("mod_attack_ki", ATTACK_KI_KEY, attack_ki_wrapper),
        patch("mod_attack_animation", ATTACK_ANIMATION_KEY, attack_animation_wrapper),
        patch("mod_action_script", ACTION_SCRIPT_KEY, action_script_wrapper),
        patch("mod_attack_flags", ATTACK_FLAGS_KEY, attack_flags_wrapper),
        patch("mod_group", GROUP_KEY, group_wrapper),
        patch("mod_level_row", LEVEL_ROW_KEY, level_row_wrapper),
        patch("mod_level_threshold", LEVEL_THRESHOLD_KEY, level_threshold_wrapper),
        patch("mod_cap", CAP_KEY, cap_wrapper),
        patch("mod_cap_check", CAP_CHECK_KEY, cap_check_wrapper),
        patch("mod_unit_class_start", CLASS_START_KEY, class_start_wrapper),
        patch("mod_unit_class_card", CLASS_CARD_KEY, class_card_wrapper),
        patch("mod_unit_class_refresh", CLASS_REFRESH_KEY, class_refresh_wrapper),
        patch("mod_unit_class_draw", CLASS_DRAW_KEY, class_draw_wrapper),
        patch("mod_unit_defence_level", DEFENCE_LEVEL_KEY, defence_level_wrapper),
        patch("mod_unit_defence_join", DEFENCE_JOIN_KEY, defence_join_wrapper),
        patch("mod_unit_exp_low", EXP_LOW_KEY, exp_low_wrapper),
        patch("mod_unit_exp_high", EXP_HIGH_KEY, exp_high_wrapper),
        patch("mod_scouter_place", SCOUTER_PLACE_KEY, scouter_place_wrapper),
    ]
}

/// Stores the 24-bit pointer `address` at direct page `offset`: the low word at `offset`, the bank at `offset + 2`.
fn store_pointer(ctx: &mut Ctx<'_>, offset: u16, address: u32) {
    ctx.write_dp16(offset, address as u16);
    ctx.write_dp8(offset + 2, (address >> 16) as u8);
}

/// `03:8769`: the unit's command list. The original's list pointer (`$1A..$1C`, A) is replaced by the pack's list when the
/// unit has one. `$18` holds `2 x unit id` (`03:8752`'s `ASL`).
fn command_list_wrapper(ctx: &mut Ctx<'_>) {
    let unit = ctx.peek_dp16(0x18) / 2;
    // A fighter's list with the card of his open form (`forms`), else the pack's list.
    let form = u8::try_from(unit)
        .ok()
        .and_then(|unit| super::forms::command_list(&super::scene_ext::Cpu(&mut *ctx), unit));
    if let Some(address) = form.or_else(|| overlay(ctx, Family::CommandList, unit)) {
        store_pointer(ctx, 0x1A, address);
        ctx.set_a(address as u16);
    }
    ctx.resume_at(COMMAND_LIST_KEY);
}

/// `01:BC5E`: the unit's name, from the pack when the unit has one. `Y` is `2 x unit id`.
fn unit_name_wrapper(ctx: &mut Ctx<'_>) {
    let unit = ctx.y() / 2;
    if let Some(address) = overlay(ctx, Family::UnitName, unit) {
        store_pointer(ctx, 0x00, address);
        ctx.set_a(address as u16);
    }
    ctx.resume_at(UNIT_NAME_KEY);
}

/// `03:870E`: the attack's name, from the pack when the attack has one. `Y` is `2 x attack id`; the name follows the
/// attack's KI cost and animation in its item.
fn attack_name_wrapper(ctx: &mut Ctx<'_>) {
    let attack = ctx.y() / 2;
    if let Some(item) = overlay(ctx, Family::Attack, attack) {
        let name = item + ATTACK_NAME_AT;
        store_pointer(ctx, 0x00, name);
        ctx.set_a(name as u16);
    }
    ctx.resume_at(ATTACK_NAME_KEY);
}

/// `03:87D0`: an attack's KI cost, from the pack when the attack has one. `X` is the command id.
fn attack_ki_wrapper(ctx: &mut Ctx<'_>) {
    let attack = ctx.x();
    if let Some(item) = overlay(ctx, Family::Attack, attack) {
        let ki = ctx.peek8(item);
        ctx.set_al(ki);
    }
    ctx.resume_at(ATTACK_KI_KEY);
}

/// The entry of `1D:8E3A` for an attack that borrows the animation of the original attack `like`. The plain blow (0) has
/// none: the game does not read the table for it, and what stands at its place is no effect.
fn effect_entry(like: u8) -> Option<u32> {
    (like != 0).then(|| ANIMATION_TABLE + u32::from(like))
}

/// `05:AB14`: an attack's animation, from the pack when the attack has one: the byte `1D:8E3A` holds for the original attack
/// the pack names (`animation_like`, the second byte of the item). `X` is the command id. One like the plain blow goes
/// where the plain blow goes, past the store of an effect.
fn attack_animation_wrapper(ctx: &mut Ctx<'_>) {
    let attack = ctx.x();
    if let Some(item) = overlay(ctx, Family::Attack, attack) {
        let Some(entry) = effect_entry(ctx.peek8(item + 1)) else {
            ctx.resume_at(NO_EFFECT);
            return;
        };
        let animation = ctx.peek8(entry);
        ctx.set_al(animation);
    }
    ctx.resume_at(ATTACK_ANIMATION_KEY);
}

/// The original attack that the pack's attack `attack` borrows from (`animation_like`), when the image has the attack.
fn borrowed_attack(ctx: &Ctx<'_>, attack: u16) -> Option<u8> {
    overlay(ctx, Family::Attack, attack).map(|item| ctx.peek8(item + 1))
}

/// [`ACTION_SCRIPT_KEY`]: the script of the action of a pack's attack. A is the command id.
fn action_script_wrapper(ctx: &mut Ctx<'_>) {
    match borrowed_attack(ctx, u16::from(ctx.al())) {
        Some(0) => ctx.resume_at(NO_ACTION_SCRIPT),
        like => {
            if let Some(like) = like {
                ctx.set_al(like);
            }
            ctx.resume_at(ACTION_SCRIPT_KEY);
        }
    }
}

/// [`ATTACK_FLAGS_KEY`]: the flags of a pack's attack. A is the command id.
fn attack_flags_wrapper(ctx: &mut Ctx<'_>) {
    if let Some(like) = borrowed_attack(ctx, u16::from(ctx.al())) {
        ctx.set_al(like);
    }
    ctx.resume_at(ATTACK_FLAGS_KEY);
}

/// `01:F630`: the battle sprite of an enemy. The original takes the pose set of `01:FCA7[unit]`; a unit that borrows a sprite
/// takes the set of its `sprite_like` instead. `X` is the unit id.
fn sprite_wrapper<const KEY: u32>(ctx: &mut Ctx<'_>) {
    let unit = ctx.x();
    if let Some(item) = overlay(ctx, Family::Unit, unit) {
        let sprite = ctx.peek8(item + UNIT_SPRITE_AT);
        if sprite != NO_SPRITE {
            let pose = ctx.peek8(SPRITE_TABLE + u32::from(sprite));
            ctx.set_al(pose);
        }
    }
    ctx.resume_at(KEY);
}

/// The unit whose anchor word the reader at `key` loads with `X`: at [`BACK_ANCHOR_KEY`] `X` is 2 x the unit id, doubled in
/// 16 bits (`01:F9E4`); at [`UNIT_ANCHOR_KEY`] it was doubled in 8 bits (`01:FA2A`), which loses bit 7 of a unit from 128
/// up, so the unit is the one of the record (`record_unit`, `+01`), which `01:FA27` loaded.
fn anchored_unit(key: u32, x: u16, record_unit: u8) -> u16 {
    if key == UNIT_ANCHOR_KEY { u16::from(record_unit) } else { x / 2 }
}

/// `01:FA32`: the anchor of an enemy's picture, for the position setup of the slots below `$60` (`01:FA1A`), and `01:F9EA`,
/// for the slots from `$60` up. A unit that borrows a sprite takes its `sprite_like`'s anchor, as it takes the pose set in
/// [`sprite_wrapper`]. `Y` is the slot's offset; `X` is 2 x the unit id ([`anchored_unit`]).
fn unit_anchor_wrapper<const KEY: u32>(ctx: &mut Ctx<'_>) {
    let record_unit = ctx.peek_db8(ENEMY_RECORDS.wrapping_add(ctx.y()).wrapping_add(1));
    let unit = anchored_unit(KEY, ctx.x(), record_unit);
    if let Some(item) = overlay(ctx, Family::Unit, unit) {
        let sprite = ctx.peek8(item + UNIT_SPRITE_AT);
        if sprite != NO_SPRITE {
            let anchor = ctx.peek16(ANCHOR_TABLE + 2 * u32::from(sprite));
            ctx.set_a(anchor);
        }
    }
    ctx.resume_at(KEY);
}

/// `01:FBD7`: the picture source of an enemy, for the draw of the slots below `$60` (`01:FBB0`). A unit that borrows a sprite
/// takes its `sprite_like`'s source, as it takes the pose set in [`sprite_wrapper`]. `X` is the unit id.
fn unit_source_wrapper<const KEY: u32>(ctx: &mut Ctx<'_>) {
    let unit = ctx.x();
    if let Some(item) = overlay(ctx, Family::Unit, unit) {
        let sprite = ctx.peek8(item + UNIT_SPRITE_AT);
        if sprite != NO_SPRITE {
            let source = ctx.peek8(SOURCE_TABLE + u32::from(sprite));
            ctx.set_al(source);
        }
    }
    ctx.resume_at(KEY);
}

/// Whether `unit` is a pack's new one: past the original's tables, with a pack row.
fn is_new_unit(ctx: &Ctx<'_>, unit: u16) -> bool {
    unit >= ORIGINAL_UNITS && overlay(ctx, Family::Unit, unit).is_some()
}

/// The slot a new unit uses on turn `turn`, and the turn to count from next: the slots of the moves `ids` (its command
/// list's ids) in order, blank lines left out. A turn past the last starts again at the first.
fn move_in_turn(ids: &[u8], turn: u8) -> (u8, u8) {
    let slots: Vec<u8> =
        (0_u8..).zip(ids).filter(|&(_, &id)| id != NO_MOVE).map(|(slot, _)| slot).collect();
    match slots.get(usize::from(turn)) {
        Some(&slot) => (slot, turn),
        None => (slots.first().copied().unwrap_or(0), 0),
    }
}

/// Whether `unit` is an enemy of a battle whose group attacks normally (`normal_attacks`, [`Family::GroupRules`]): it is
/// one of the group's units. A party member is not one, so Auto keeps its moves.
fn attacks_normally(ctx: &Ctx<'_>, unit: u8) -> bool {
    let group = ctx.peek8(BATTLE_GROUP);
    overlay(ctx, Family::GroupRules, u16::from(group))
        .is_some_and(|at| ctx.peek8(at) & GROUP_NORMAL_ATTACKS != 0)
        && super::drops::group_units(ctx, group).contains(&unit)
}

/// [`MOVE_PATTERN_KEY`]: the move of a new unit's turn (A the unit, `$10` the turn counter, which the caller keeps): the
/// slot goes to the routine's own store.
fn move_pattern_wrapper(ctx: &mut Ctx<'_>) {
    if attacks_normally(ctx, ctx.al()) {
        // Slot 0, as for an original unit whose pattern byte is 0.
        ctx.set_al(0);
        ctx.resume_at(MOVE_CHOSEN);
        return;
    }
    let unit = u16::from(ctx.al());
    let list = is_new_unit(ctx, unit).then(|| overlay(ctx, Family::CommandList, unit)).flatten();
    let Some(list) = list else {
        ctx.resume_at(MOVE_PATTERN_KEY);
        return;
    };
    let count = u32::from(ctx.peek8(list));
    let ids: Vec<u8> = (0..count).map(|slot| ctx.peek8(list + 1 + slot)).collect();
    let (slot, turn) = move_in_turn(&ids, ctx.peek_dp8(0x10));
    ctx.write_dp8(0x10, turn);
    ctx.set_al(slot);
    ctx.resume_at(MOVE_CHOSEN);
}

/// [`SPECIAL_MOVE_KEY`]: a new unit has no special move of a card, nor has an enemy of a group that attacks normally.
fn special_move_wrapper(ctx: &mut Ctx<'_>) {
    if is_new_unit(ctx, u16::from(ctx.al())) || attacks_normally(ctx, ctx.al()) {
        ctx.set_al(NO_MOVE);
        ctx.resume_at(SPECIAL_MOVE_DONE);
    } else {
        ctx.resume_at(SPECIAL_MOVE_KEY);
    }
}

/// [`DROPS_KEY`]: a new group has no table row, so it drops what its pack units drop and its loot (`drops`) and nothing else.
fn drops_wrapper(ctx: &mut Ctx<'_>) {
    let new = ctx.peek_db8(GROUP_INDEX) >= ORIGINAL_GROUPS;
    if new {
        super::drops::add_pack_drops(ctx);
    }
    ctx.resume_at(if new { DROPS_DONE } else { DROPS_KEY });
}

/// `05:C353`: 2 x the unit a side record is drawn as, in A, about to index the anchor words (`01:FD79`, units 0 to 104): a
/// unit that borrows a sprite is anchored as its `sprite_like`.
fn side_anchor_wrapper(ctx: &mut Ctx<'_>) {
    if let Some(item) = overlay(ctx, Family::Unit, ctx.a() / 2) {
        let sprite = ctx.peek8(item + UNIT_SPRITE_AT);
        if sprite != NO_SPRITE {
            ctx.set_a(2 * u16::from(sprite));
        }
    }
    ctx.resume_at(SIDE_ANCHOR_KEY);
}

/// The index `01:E896` takes the scouter's place by: `a`, the unit doubled in 8 bits, or for a pack unit that borrows a
/// sprite (`sprite`, its byte) 2 x that sprite, as for its other pictures' tables.
fn scouter_index(a: u16, sprite: Option<u8>) -> u16 {
    match sprite {
        Some(sprite) if sprite != NO_SPRITE => 2 * u16::from(sprite),
        _ => a,
    }
}

/// [`SCOUTER_PLACE_KEY`]: the scouter's reading over a pack unit is placed as over its `sprite_like`. The unit is the
/// record's (`+01` at `Y`): the doubled byte in A has lost bit 7 of a unit from 128 up.
fn scouter_place_wrapper(ctx: &mut Ctx<'_>) {
    let unit = ctx.peek_db8(ENEMY_RECORDS.wrapping_add(ctx.y()).wrapping_add(1));
    let sprite =
        overlay(ctx, Family::Unit, u16::from(unit)).map(|item| ctx.peek8(item + UNIT_SPRITE_AT));
    let index = scouter_index(ctx.a(), sprite);
    ctx.set_a(index);
    ctx.resume_at(SCOUTER_PLACE_KEY);
}

/// `01:F99B`: the piece list of an enemy, for the sprite staging of the slots below `$60` (`01:F983`, with `Y` the slot's
/// offset). A unit that borrows a sprite takes its `sprite_like`'s pointer, as it takes the pose set in [`sprite_wrapper`].
fn unit_pieces_wrapper(ctx: &mut Ctx<'_>) {
    let unit = u16::from(ctx.peek_db8(ENEMY_RECORDS.wrapping_add(ctx.y()).wrapping_add(1)));
    if let Some(item) = overlay(ctx, Family::Unit, unit) {
        let sprite = ctx.peek8(item + UNIT_SPRITE_AT);
        if sprite != NO_SPRITE {
            let pieces = ctx.peek16(PIECES_TABLE + 2 * u32::from(sprite));
            ctx.set_a(pieces);
        }
    }
    ctx.resume_at(UNIT_PIECES_KEY);
}

/// `01:F596`: the unit id an enemy slot is listed by in the battle's tile staging (`01:F586`, read by `05:BE54`), for a live
/// slot (`Y` its offset). A unit that borrows a sprite is listed as its `sprite_like`, so its tiles are staged from that unit.
fn unit_staging_wrapper(ctx: &mut Ctx<'_>) {
    let base = ENEMY_RECORDS.wrapping_add(ctx.y());
    if ctx.peek_db8(base) & 0x40 != 0 {
        let unit = u16::from(ctx.peek_db8(base.wrapping_add(1)));
        if let Some(item) = overlay(ctx, Family::Unit, unit) {
            let sprite = ctx.peek8(item + UNIT_SPRITE_AT);
            if sprite != NO_SPRITE {
                ctx.set_al(sprite);
            }
        }
    }
    ctx.resume_at(UNIT_STAGING_KEY);
}

/// The unit in A, about to be looked up in one of the battle's picture tables (`1E:CB06`, and `02:A597` for
/// [`BACK_PIECES_KEY`]; units 0 to 104): a unit that borrows a sprite is looked up as its `sprite_like`. Either side of a battle is drawn from there, so this is what gives a party
/// member of a pack unit its picture. The byte is the whole unit id: the original masks it to seven bits after this.
fn picture_wrapper<const KEY: u32>(ctx: &mut Ctx<'_>) {
    if let Some(item) = overlay(ctx, Family::Unit, u16::from(ctx.al())) {
        let sprite = ctx.peek8(item + UNIT_SPRITE_AT);
        if sprite != NO_SPRITE {
            ctx.set_al(sprite);
        }
    }
    ctx.resume_at(KEY);
}

/// `01:F6B5`: a slot of an encounter group, from the pack when the group has one. `X` is `5 x group + slot`.
fn group_wrapper(ctx: &mut Ctx<'_>) {
    let group = ctx.peek_db8(GROUP_INDEX);
    let slot = ctx.x().wrapping_sub(5 * u16::from(group));
    if slot < 5
        && let Some(item) = overlay(ctx, Family::Group, u16::from(group))
    {
        let unit = ctx.peek8(item + u32::from(slot));
        ctx.set_al(unit);
    }
    ctx.resume_at(GROUP_KEY);
}

/// `00:8A3F`: the pointer of a character's level rows, from the pack when the character has rows. `Y` is the record's offset
/// (the character id is at `+1C`); the caller then reads the row of the level at `Y`, 11 bytes each.
fn level_row_wrapper(ctx: &mut Ctx<'_>) {
    level_rows(ctx);
    ctx.resume_at(LEVEL_ROW_KEY);
}

/// [`LEVEL_THRESHOLD_KEY`]: the same pointer for the level-up check's own load; it goes on at its own key.
fn level_threshold_wrapper(ctx: &mut Ctx<'_>) {
    level_rows(ctx);
    ctx.resume_at(LEVEL_THRESHOLD_KEY);
}

/// The pack's level rows of the character whose record is at `Y`, stored as the pointer at `$00..$02`.
fn level_rows(ctx: &mut Ctx<'_>) {
    let record = ctx.y();
    let character = ctx.peek_db8(PARTY_RECORDS.wrapping_add(record) + 0x1C);
    if let Some(address) = overlay(ctx, Family::LevelRows, u16::from(character)) {
        store_pointer(ctx, 0x00, address);
    }
}

/// `03:84FB`: a character's level cap, from the pack when the character has one. `X` is the character id. The flags are set
/// as the original's load sets them (the `BEQ` that follows tests them).
fn cap_wrapper(ctx: &mut Ctx<'_>) {
    let character = ctx.x();
    if let Some(item) = overlay(ctx, Family::LevelCap, character) {
        let cap = ctx.peek8(item);
        ctx.set_al(cap);
        ctx.set_nz8(cap);
    }
    ctx.resume_at(CAP_KEY);
}

/// `03:847A`: a character's level cap at the level-up path, from the pack when the character has one. `X` is the character id.
fn cap_check_wrapper(ctx: &mut Ctx<'_>) {
    let character = ctx.x();
    if let Some(item) = overlay(ctx, Family::LevelCap, character) {
        let cap = ctx.peek8(item);
        ctx.set_al(cap);
    }
    ctx.resume_at(CAP_CHECK_KEY);
}

/// Copies fields (`(row offset, record offset)`) of the pack row of the unit of the party record at `Y`, when it has one,
/// into the record.
fn copy_to_record(ctx: &mut Ctx<'_>, fields: &[(u32, u16)]) {
    let record = PARTY_RECORDS.wrapping_add(ctx.y());
    let unit = u16::from(ctx.peek_db8(record.wrapping_add(1)));
    if let Some(item) = overlay(ctx, Family::Unit, unit) {
        for &(from, to) in fields {
            let value = ctx.peek8(item + from);
            ctx.write_db8(record.wrapping_add(to), value);
        }
    }
}

/// [`CLASS_START_KEY`]: the defence factor and the class the battle's start gives a record.
fn class_start_wrapper(ctx: &mut Ctx<'_>) {
    copy_to_record(ctx, &[(ROW_DEFENCE, RECORD_DEFENCE), (ROW_CLASS, RECORD_CLASS)]);
    ctx.resume_at(CLASS_START_KEY);
}

/// [`CLASS_REFRESH_KEY`]: the class `01:C0FD` gives a record.
fn class_refresh_wrapper(ctx: &mut Ctx<'_>) {
    copy_to_record(ctx, &[(ROW_CLASS, RECORD_CLASS)]);
    ctx.resume_at(CLASS_REFRESH_KEY);
}

/// [`CLASS_DRAW_KEY`]: a party record whose byte `+1B` is not a card class takes its unit's.
fn class_draw_wrapper(ctx: &mut Ctx<'_>) {
    let record = PARTY_RECORDS.wrapping_add(ctx.y());
    if ctx.peek_db8(record.wrapping_add(RECORD_CLASS)) >= CLASSES {
        let unit = u16::from(ctx.peek_db8(record.wrapping_add(1)));
        let row =
            overlay(ctx, Family::Unit, unit).unwrap_or(UNIT_ROWS + u32::from(unit) * UNIT_ROW);
        let class = ctx.peek8(row + ROW_CLASS);
        ctx.write_db8(record.wrapping_add(RECORD_CLASS), class);
    }
    ctx.resume_at(CLASS_DRAW_KEY);
}

/// [`DEFENCE_LEVEL_KEY`]: the defence factor `03:8660` gives a record.
fn defence_level_wrapper(ctx: &mut Ctx<'_>) {
    copy_to_record(ctx, &[(ROW_DEFENCE, RECORD_DEFENCE)]);
    ctx.resume_at(DEFENCE_LEVEL_KEY);
}

/// [`DEFENCE_JOIN_KEY`]: the defence factor `03:B248` gives a record.
fn defence_join_wrapper(ctx: &mut Ctx<'_>) {
    copy_to_record(ctx, &[(ROW_DEFENCE, RECORD_DEFENCE)]);
    ctx.resume_at(DEFENCE_JOIN_KEY);
}

/// The pack item of the unit whose row a reader indexes with `X` (14 x the unit id), when it has one.
fn unit_of_row(ctx: &Ctx<'_>) -> Option<u32> {
    let row = ctx.x();
    if !row.is_multiple_of(UNIT_ROW_LEN) {
        return None;
    }
    overlay(ctx, Family::Unit, row / UNIT_ROW_LEN)
}

/// [`CLASS_CARD_KEY`]: the class by unit id of `05:94A1`, in A, and for a new unit that borrows a sprite the weights of its
/// `sprite_like` in `$03`, in place of the word the original read past the end of its table.
fn class_card_wrapper(ctx: &mut Ctx<'_>) {
    if let Some(item) = unit_of_row(ctx) {
        let class = ctx.peek8(item + ROW_CLASS);
        ctx.set_al(class);
        let sprite = ctx.peek8(item + UNIT_SPRITE_AT);
        if ctx.x() / UNIT_ROW_LEN >= ORIGINAL_UNITS && sprite != NO_SPRITE {
            let weights = ctx.peek16(CARD_WEIGHTS + 2 * u32::from(sprite));
            ctx.write_dp16(0x03, weights);
        }
    }
    ctx.resume_at(CLASS_CARD_KEY);
}

/// [`EXP_LOW_KEY`]: the low word of a defeated enemy's EXP, in A.
fn exp_low_wrapper(ctx: &mut Ctx<'_>) {
    if let Some(item) = unit_of_row(ctx) {
        let low = ctx.peek16(item + ROW_EXP);
        ctx.set_a(low);
    }
    ctx.resume_at(EXP_LOW_KEY);
}

/// [`EXP_HIGH_KEY`]: the high byte of that EXP, in A.
fn exp_high_wrapper(ctx: &mut Ctx<'_>) {
    if let Some(item) = unit_of_row(ctx) {
        let high = ctx.peek8(item + ROW_EXP + 2);
        ctx.set_al(high);
    }
    ctx.resume_at(EXP_HIGH_KEY);
}

/// The 15 bytes of the unit item at `item`: its row and its sprite byte.
fn row_at(ctx: &Ctx<'_>, item: u32) -> [u8; UNIT_ITEM_LEN] {
    let mut row = [0; UNIT_ITEM_LEN];
    for (offset, byte) in row.iter_mut().enumerate() {
        *byte = ctx.peek8(item + offset as u32);
    }
    row
}

/// The 24-bit BP of a unit row (bytes 4 to 6).
fn row_bp(row: &[u8; UNIT_ITEM_LEN]) -> u32 {
    u32::from_le_bytes([row[ROW_BP], row[ROW_BP + 1], row[ROW_BP + 2], 0])
}

/// Writes the fields of a record that `01:F719`, `00:8A69` and `03:BCF2` take from a unit row, at the record `base`: the level
/// (`+02`), HP (`+03`, maximum `+0A`), KI (`+05`, maximum `+0C`), BP (`+07..+09`), tie (`+0E`), the defence factor (`+17`) and
/// the class (`+1B`). The EXP (`+0F..+11`) and the flags (`+00`) are not written: the original leaves them to its own code.
fn write_record(ctx: &mut Ctx<'_>, base: u16, row: &[u8; UNIT_ITEM_LEN], bp: u32) {
    let hp = u16::from_le_bytes([row[2], row[3]]);
    let ki = u16::from_le_bytes([row[7], row[8]]);
    ctx.write_db8(base + 0x02, row[1]);
    ctx.write_db16(base + 0x03, hp);
    ctx.write_db16(base + 0x0A, hp);
    ctx.write_db16(base + 0x05, ki);
    ctx.write_db16(base + 0x0C, ki);
    let [bp0, bp1, bp2, _] = bp.to_le_bytes();
    ctx.write_db8(base + 0x07, bp0);
    ctx.write_db8(base + 0x08, bp1);
    ctx.write_db8(base + 0x09, bp2);
    ctx.write_db8(base + 0x0E, row[10]);
    ctx.write_db8(base + 0x17, row[9]);
    ctx.write_db8(base + 0x1B, row[0]);
}

/// The packed BCD of the two low decimal digits of `bp`, as `06:E969` leaves them in `$03` (the digits' value as a byte).
fn bcd_low_digits(bp: u32) -> u8 {
    let low = (bp % 100) as u8;
    ((low / 10) << 4) | (low % 10)
}

/// The BP `01:F719` gives an enemy from its unit row: the row's BP less the packed digits `divisor`, plus or minus the
/// correction word `correction`. The seed's bit 0 chooses the sign (clear: plus). The plus path does what the original does
/// with its borrow: the subtraction's borrow stays out of the high byte (the `CLC` before its add), so the result can be
/// 65536 more than exact arithmetic gives; the minus path borrows exactly.
fn enemy_bp(row_bp: u32, divisor: u8, correction: u16, seed: u8) -> u32 {
    let low = row_bp as u16;
    let high = (row_bp >> 16) as u8;
    if seed & 1 == 0 {
        let (sum, carry) = low.wrapping_sub(u16::from(divisor)).overflowing_add(correction);
        (u32::from(high.wrapping_add(u8::from(carry))) << 16) | u32::from(sum)
    } else {
        let value = i64::from(low) - i64::from(divisor) - i64::from(correction);
        let borrow = u8::from(value < 0);
        (u32::from(high.wrapping_sub(borrow)) << 16) | (value & 0xFFFF) as u32
    }
}

/// `01:F7DF`: the end of an enemy slot's record in `01:F719`. A live slot whose unit has a pack row takes the row's fields, and
/// its BP the way `01:F719` computes one. `Y` is the slot's offset in the enemy records.
fn enemy_stats_wrapper(ctx: &mut Ctx<'_>) {
    let base = ENEMY_RECORDS.wrapping_add(ctx.y());
    if ctx.peek_db8(base) == 0 {
        ctx.resume_at(ENEMY_STATS_KEY);
        return;
    }
    let unit = u16::from(ctx.peek_db8(base.wrapping_add(1)));
    if let Some(item) = overlay(ctx, Family::Unit, unit) {
        let row = row_at(ctx, item);
        let row_bp = row_bp(&row);
        let divisor = bcd_low_digits(row_bp);
        let correction = ctx.peek16(BP_CORRECTION + 2 * u32::from(divisor & 7));
        let seed = ctx.peek_dp8(RNG_SEED);
        let bp = enemy_bp(row_bp, divisor, correction, seed);
        write_record(ctx, base, &row, bp);
    }
    ctx.resume_at(ENEMY_STATS_KEY);
}

/// `00:8AD5`: the stats of a character 8 to 10 (not 11), from unit row `id + 26` when the unit has a pack row (`00:8A69`
/// copies the ROM row here). `Y` is the record's offset.
fn character_stats_wrapper(ctx: &mut Ctx<'_>) {
    let record = ctx.y();
    let character = ctx.peek_db8(PARTY_RECORDS.wrapping_add(record) + 0x1C);
    if (8..=255).contains(&character) && character != 11 {
        // The original adds 26 in 8 bits (`CLC; ADC #$1A`), so the unit id wraps.
        let unit = u16::from(character.wrapping_add(26));
        if let Some(item) = overlay(ctx, Family::Unit, unit) {
            let row = row_at(ctx, item);
            let bp = row_bp(&row);
            write_record(ctx, PARTY_RECORDS.wrapping_add(record), &row, bp);
        }
    }
    ctx.resume_at(CHARACTER_STATS_KEY);
}

/// `03:BD53`: the party record `03:BCF2` has built from the unit its `+01` names, from the pack's row when the unit has one.
/// `Y` is the record's offset. The BP is copied exactly, as `03:BCF2` copies it.
fn party_stats_wrapper(ctx: &mut Ctx<'_>) {
    let record = ctx.y();
    let unit = u16::from(ctx.peek_db8(PARTY_RECORDS.wrapping_add(record) + 0x01));
    if let Some(item) = overlay(ctx, Family::Unit, unit) {
        let row = row_at(ctx, item);
        let bp = row_bp(&row);
        write_record(ctx, PARTY_RECORDS.wrapping_add(record), &row, bp);
    }
    ctx.resume_at(PARTY_STATS_KEY);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `01:FA2A` doubles the unit id in 8 bits, so `X` names the unit 128 below one from 128 up; `01:F9E4` doubles it in 16.
    /// `01:E895` doubles the unit in 8 bits; a pack unit is placed as its `sprite_like`, from its whole id.
    #[test]
    fn the_scouter_places_its_reading_by_the_sprite_like_of_a_pack_unit() {
        assert_eq!(scouter_index(0x00, Some(56)), 112, "unit 128 that borrows 56");
        assert_eq!(scouter_index(0x2A, None), 0x2A, "an original unit");
        assert_eq!(scouter_index(0x2A, Some(NO_SPRITE)), 0x2A, "a pack row without a sprite");
    }

    #[test]
    fn the_anchor_of_an_enemy_is_found_by_its_whole_unit_id() {
        assert_eq!(anchored_unit(UNIT_ANCHOR_KEY, 0x00, 128), 128);
        assert_eq!(anchored_unit(UNIT_ANCHOR_KEY, 0x02, 129), 129);
        assert_eq!(anchored_unit(UNIT_ANCHOR_KEY, 0xD2, 105), 105);
        assert_eq!(anchored_unit(BACK_ANCHOR_KEY, 0x1FC, 0), 254);
    }

    #[test]
    fn the_keys_are_the_instructions_named_in_the_documentation() {
        assert_eq!(COMMAND_LIST_KEY, 0x03_8769);
        assert_eq!(UNIT_NAME_KEY, 0x01_BC5E);
        assert_eq!(ENEMY_STATS_KEY, 0x01_F7DF);
        assert_eq!(CHARACTER_STATS_KEY, 0x00_8AD5);
        assert_eq!(PARTY_STATS_KEY, 0x03_BD53);
        assert_eq!(SPRITE_KEY, 0x01_F630);
        assert_eq!(UNIT_ANCHOR_KEY, 0x01_FA32);
        assert_eq!(UNIT_SOURCE_KEY, 0x01_FBD7);
        assert_eq!(UNIT_PIECES_KEY, 0x01_F99B);
        assert_eq!(UNIT_STAGING_KEY, 0x01_F596);
        assert_eq!(BACK_SOURCE_KEY, 0x01_F9CC);
        assert_eq!(BACK_ANCHOR_KEY, 0x01_F9EA);
        assert_eq!(BACK_SPRITE_KEY, 0x01_FA60);
        assert_eq!(SIDE_ANCHOR_KEY, 0x05_C353);
        assert_eq!(BACK_PIECES_KEY, 0x01_F4F5);
        assert_eq!((DROPS_KEY, DROPS_DONE), (0x05_B152, 0x05_B19C));
        assert_eq!(ACTION_BYTE_KEYS, [0x05_B2BE, 0x05_85E3]);
        assert_eq!((ACTION_SCRIPT_KEY, NO_ACTION_SCRIPT), (0x05_88AE, 0x05_88BF));
        assert_eq!(ATTACK_FLAGS_KEY, 0x05_BDB8);
        assert_eq!(KIND_KEYS, [0x05_B573, 0x05_B587]);
        assert_eq!(ACTION_BITS_KEY, 0x05_9F50);
        assert_eq!((MOVE_PATTERN_KEY, MOVE_CHOSEN), (0x03_8F1B, 0x03_8F4D));
        assert_eq!((SPECIAL_MOVE_KEY, SPECIAL_MOVE_DONE), (0x03_89F2, 0x03_8A07));
        assert_eq!(DRAWN_AS_KEYS, [0x05_8FFC, 0x05_A01A, 0x05_A020, 0x05_B0C1, 0x05_B0FC]);
        assert_eq!(GROUP_KEY, 0x01_F6B5);
        assert_eq!(LEVEL_ROW_KEY, 0x00_8A3F);
        assert_eq!(LEVEL_THRESHOLD_KEY, 0x03_84EB);
        assert_eq!(CAP_KEY, 0x03_84FB);
        assert_eq!(CAP_CHECK_KEY, 0x03_847A);
        assert_eq!(CLASS_START_KEY, 0x06_E917);
        assert_eq!(CLASS_CARD_KEY, 0x05_94C8);
        assert_eq!(CLASS_REFRESH_KEY, 0x01_C115);
        assert_eq!(CLASS_DRAW_KEY, 0x01_C0D2);
        assert_eq!(DEFENCE_LEVEL_KEY, 0x03_867A);
        assert_eq!(DEFENCE_JOIN_KEY, 0x03_B25F);
        assert_eq!(EXP_LOW_KEY, 0x1D_8C54);
        assert_eq!(EXP_HIGH_KEY, 0x1D_8C60);
    }

    #[test]
    fn an_attack_like_the_plain_blow_names_no_effect() {
        assert_eq!(
            effect_entry(0),
            None,
            "the game reads no effect for the plain blow: its entry is not one"
        );
        assert_eq!(effect_entry(25), Some(ANIMATION_TABLE + 25));
    }

    #[test]
    fn a_new_unit_uses_its_moves_in_turn_and_skips_the_blank_lines() {
        let ids = [0, 57, NO_MOVE, 73];
        assert_eq!(move_in_turn(&ids, 0), (0, 0));
        assert_eq!(move_in_turn(&ids, 1), (1, 1));
        assert_eq!(move_in_turn(&ids, 2), (3, 2));
        assert_eq!(move_in_turn(&ids, 3), (0, 0), "round again");
        assert_eq!(move_in_turn(&ids, 200), (0, 0));
        assert_eq!(move_in_turn(&[0], 5), (0, 0));
    }

    #[test]
    fn no_key_is_a_cheat_key_and_all_are_patches_that_cost_nothing() {
        let cheats = crate::cheats::entry_points();
        for entry in hook_entries() {
            assert!(!cheats.contains(&entry.key), "{} is a cheat's key", entry.name);
            assert_eq!(entry.mode, HookMode::Patch, "{}", entry.name);
            assert_eq!(entry.cycles, Some(0), "{}", entry.name);
        }
    }

    #[test]
    fn the_digits_are_the_packed_bcd_of_the_bp_mod_100() {
        assert_eq!(bcd_low_digits(123_456), 0x56);
        assert_eq!(bcd_low_digits(65_536), 0x36);
        assert_eq!(bcd_low_digits(0), 0x00);
        assert_eq!(bcd_low_digits(99), 0x99);
        assert_eq!(bcd_low_digits(16_777_215), 0x15);
    }

    #[test]
    fn the_minus_path_borrows_exactly_and_the_plus_path_keeps_its_borrow_out_of_the_high_byte() {
        // Minus: 65536 - 54 - 100 = 65382, exact.
        assert_eq!(enemy_bp(65_536, 54, 100, 0x01), 65_382);
        // Plus: low 0 - 54 wraps to 0xFFCA, plus 100 is 0x002E with a carry, so the high byte goes to 2: 131118, where the exact sum is 65582.
        assert_eq!(enemy_bp(65_536, 54, 100, 0x00), 131_118);
        // Without a borrow the two agree: 300000 - 6 + 50 (the divisor 0x06, the correction 50).
        assert_eq!(enemy_bp(300_000, 0x06, 50, 0x00), 300_044);
        assert_eq!(enemy_bp(300_000, 0x06, 50, 0x01), 299_944);
    }

    #[test]
    fn the_bp_of_a_row_is_its_three_bytes_and_the_layouts_are_the_ssd_mod_ones() {
        // The fields a record takes from a unit row (`units.md`): class 0, level 1, HP 2..3, BP 4..6, KI 7..8, defence 9, tie 10.
        let mut row = [0_u8; UNIT_ITEM_LEN];
        row[0] = 3;
        row[1] = 9;
        row[2..4].copy_from_slice(&300_u16.to_le_bytes());
        row[4..7].copy_from_slice(&[0x40, 0x42, 0x0F]);
        row[7..9].copy_from_slice(&50_u16.to_le_bytes());
        row[9] = 30;
        row[10] = 7;
        assert_eq!(row_bp(&row), 0x0F_4240);
        assert_eq!(ssd_mod::tables::LEVEL_ROW_LEN, 11, "the level row is 11 bytes");
        assert_eq!(ATTACK_NAME_AT, 2, "an attack's name follows its KI and animation");
    }
}

/// The level-up check (`03:841E`) run headless on the batch 4a test pack, which gives character 0 a cap of 100 and a curve
/// past the original's rows (`.work/m10/tables-pack`, copied from the batch's scratch; the pack is ours, not the ROM's).
#[cfg(test)]
mod level_check_rom {
    use ssd_oracle::{Joypad, Machine, MemorySaveStore, NullAudio, StatusRegister, Stops};

    /// The bus address of the routine's call stub: `jsl $03:841E` is written here and run from `$7F:FE00`.
    const STUB: u32 = 0x7F_FE00;
    /// The address the stub returns to (after its four bytes).
    const BACK: u32 = STUB + 4;
    /// `$7E:0B00`: the first party record; `+02` its level, `+0F..+11` its EXP (24 bits).
    const RECORD: u32 = 0x7E_0B00;

    #[test]
    #[ignore = "needs SSD_ROM_PATH and the test pack in .work/m10/tables-pack"]
    fn one_call_of_the_check_takes_goku_from_47_to_100_with_the_pack_curve() {
        let raw = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let rom = ssd_rom::normalize(&raw, None).unwrap().bytes;
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.work/m10/tables-pack");
        let pack = ssd_mod::Pack::from_dir(&dir).unwrap();
        let image = ssd_mod::build(&rom, &[pack], None).unwrap().bytes;
        let mut machine = Machine::with_image(
            image,
            ssd_rom::crc32(&rom),
            Box::new(MemorySaveStore::default()),
            ssd_oracle::DEFAULT_WRAM_SEED,
        )
        .unwrap();
        let mut table = ssd_oracle::HookTable::new();
        crate::mods::install(&mut table);
        machine.set_hook_table(Some(table));
        // Boot: the game runs its title with no input, so the work RAM is the game's own before the record is staged.
        let frame = Stops { frame_end: true, ..Stops::default() };
        for _ in 0..300 {
            machine.run(&frame, &mut |_| Joypad::default(), &mut NullAudio, 1).unwrap();
        }
        // Goku (character 0, unit 0x39 is not needed by the check), present (`$C0`), level 47, EXP 100 000 (`$0186A0`).
        machine.write_wram(RECORD, &[0xC0]).unwrap();
        machine.write_wram(RECORD + 0x02, &[47]).unwrap();
        machine.write_wram(RECORD + 0x1C, &[0]).unwrap();
        machine.write_wram(RECORD + 0x0F, &[0xA0, 0x86, 0x01]).unwrap();
        machine.write_wram(STUB, &[0x22, 0x1E, 0x84, 0x03]).unwrap();
        let mut registers = machine.cpu_registers();
        registers.pbr = (STUB >> 16) as u8;
        registers.pc = (STUB & 0xFFFF) as u16;
        registers.dbr = 0;
        registers.d = 0;
        registers.y = 0;
        registers.p = StatusRegister::from(0x24);
        machine.set_cpu_registers(registers);
        machine.set_breakpoint(BACK);
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        let stopped = machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 2).unwrap();
        assert!(
            matches!(stopped, ssd_oracle::Stopped::Breakpoint { key } if key == BACK),
            "the check did not return: {stopped:?}"
        );
        let wram = machine.wram();
        let level = wram[(RECORD - 0x7E_0000) as usize + 0x02];
        let exp = &wram[(RECORD - 0x7E_0000) as usize + 0x0F..(RECORD - 0x7E_0000) as usize + 0x12];
        assert_eq!(level, 100, "one call of the check reaches the cap of the pack");
        assert_eq!(exp, [0xA0, 0x86, 0x01], "the EXP is not spent by the check");
    }
}
