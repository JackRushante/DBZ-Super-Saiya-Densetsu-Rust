//! The scene commands: one table that the assembler and the decompiler both use.
//!
//! Opcodes `$00` to `$32` are the original engine's 51 commands (`docs/re/data/scenes.md`). The keyword
//! of each is its name in `tools/re/scenes.py`, except three that share a name there: `$08`, `$09` and
//! `$0A` are `nop`, `nop9` and `nopa`, and `$32` is `start2`. Opcodes `$33` and up are the extension
//! commands of the packs (`extension` is set): the original engine does not have them, and the game runs
//! them from a Rust wrapper (`ssd_game::mods`). The operand kinds are the ones `scenes.md` gives a
//! command; a command whose operands it does not name is given plain bytes or words. Opcodes `$36` to `$38`
//! are extension commands too: the battle of chosen fighters, a gift of an item, and the end of a chapter; `$39` is the
//! battle whose enemies may flee, `$3A` gives a party member another unit, and `$3B` flies the party to a place.
//! `$40` to `$43` are the story battles: the objectives of the next battle and the battles whose loss goes on in the story.
//! `$44` and `$45` show a scene still and take it away. `$46` is the ki drain of the next story battle and `$47` is
//! `battle.until` with a second operand, the enemy it counts (the assembler picks it, see `parser`). `$48` takes a member out of the party.
//! `$5D` and `$5E` put the party aside for a party of the moment and give it back, and `$5F` adds a guest to the next
//! battle of chosen fighters.
//! `$61` gives the party money.
//! `$59` to `$5C` are the interludes of a story battle (`battle.interlude`) and the commands of the scene played inside one.

use Kind::{
    Address, Byte, Character, Characters, ExtFlag, Flag, Group, Item, Label, Map, Message, Object,
    Outcome, Pan, Side, Sound, Still, Theme, Trigger, Word,
};

/// What an operand is: its size, its largest value and what it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A byte of plain value (a count, a timer, a number the engine reads as it is).
    Byte,
    /// A word of plain value (a coordinate).
    Word,
    /// A story flag: one byte; flag `n` is bit `n % 8` of byte `n / 8` of the 16 bytes at `$0170`.
    Flag,
    /// An extended flag (the `flagx.*` commands): a word, 0 to 2047 (see `ssd_game::mods`).
    ExtFlag,
    /// A script address in the scene's bank: a label name, or a number taken as an offset from the
    /// scene's start (the same as the label at that offset).
    Label,
    /// A message of the map's table: a word.
    Message,
    /// A map object's slot or id: one byte.
    Object,
    /// A map id: one byte.
    Map,
    /// An encounter group: one byte.
    Group,
    /// A character id: one byte.
    Character,
    /// The fighters of `battle.with`: 1 to [`MAX_FIGHTERS`] character ids, a byte each, in the party's order,
    /// then the byte [`CHARACTERS_END`]. The text writes them with spaces between.
    Characters,
    /// An object of the item list: one byte.
    Item,
    /// A sound or music number: one byte.
    Sound,
    /// A bank 0 work-RAM address, as `poke`, `zero` and `inc` take it: a word.
    Address,
    /// A scene still of the pack (`[[still]]`): one byte.
    Still,
    /// The way a still's view moves, a word of [`crate::still::Pan`] or its value, 0 to 4: one byte.
    Pan,
    /// A music theme of [`crate::music::THEMES`], `off` or `auto`: one byte.
    Theme,
    /// What starts an interlude in a battle (`battle.interlude`), a word of [`TRIGGERS`] or its value: one byte.
    Trigger,
    /// A side of a battle, `enemy` (0) or `party` (1): one byte.
    Side,
    /// The end of a battle, `won` (0) or `lost` (1): one byte.
    Outcome,
}

/// The words of a [`Kind::Trigger`], by value: an enemy's HP (one slot), the enemies' HP all together, a party fighter's HP, the
/// end of a round, a move before its effect, a move in place of its effect.
pub const TRIGGERS: [&str; 6] = ["enemy", "enemies", "fighter", "round", "move", "move_instead"];
/// The words of a [`Kind::Side`] and of a [`Kind::Outcome`], by value.
pub const SIDES: [&str; 2] = ["enemy", "party"];
pub const OUTCOMES: [&str; 2] = ["won", "lost"];

impl Kind {
    /// The size of an operand of this kind, in bytes; for [`Kind::Characters`], whose size is its list's, the
    /// smallest (one character and the end byte).
    #[must_use]
    pub const fn size(self) -> usize {
        match self {
            Self::Byte
            | Self::Flag
            | Self::Object
            | Self::Map
            | Self::Group
            | Self::Character
            | Self::Item
            | Self::Sound
            | Self::Still
            | Self::Pan
            | Self::Theme
            | Self::Trigger
            | Self::Side
            | Self::Outcome => 1,
            Self::Characters
            | Self::Word
            | Self::ExtFlag
            | Self::Label
            | Self::Message
            | Self::Address => 2,
        }
    }

    /// The largest value an operand of this kind takes.
    #[must_use]
    pub const fn max(self) -> u32 {
        match self {
            Self::ExtFlag => 2047,
            Self::Pan => 4,
            Self::Trigger => TRIGGERS.len() as u32 - 1,
            Self::Side | Self::Outcome => 1,
            _ if self.size() == 1 => 255,
            _ => 65535,
        }
    }

    /// The kind as a phrase for an error message.
    #[must_use]
    pub const fn describe(self) -> &'static str {
        match self {
            Self::Byte => "a byte",
            Self::Word => "a word",
            Self::Flag => "a flag",
            Self::ExtFlag => "an extended flag",
            Self::Label => "a label",
            Self::Message => "a message",
            Self::Object => "an object",
            Self::Map => "a map",
            Self::Group => "a group",
            Self::Character | Self::Characters => "a character",
            Self::Item => "an item",
            Self::Sound => "a sound",
            Self::Address => "an address",
            Self::Still => "a still",
            Self::Pan => "a pan",
            Self::Theme => "a theme",
            Self::Trigger => "a trigger",
            Self::Side => "a side",
            Self::Outcome => "an outcome",
        }
    }
}

/// One command: its opcode, its keyword, its operands in order, and whether it is an extension command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Op {
    /// The opcode byte.
    pub code: u8,
    /// The keyword the text uses.
    pub keyword: &'static str,
    /// The kinds of the operands, in the order they follow the opcode.
    pub operands: &'static [Kind],
    /// Whether the command is an extension (`$33` and up), which the original engine does not have.
    pub extension: bool,
}

impl Op {
    /// The length of the command in bytes: the opcode and its operands (the smallest one for `battle.with`, whose
    /// list of characters grows it).
    #[must_use]
    pub fn length(&self) -> usize {
        1 + self.operands.iter().map(|kind| kind.size()).sum::<usize>()
    }
}

const fn op(code: u8, keyword: &'static str, operands: &'static [Kind]) -> Op {
    Op { code, keyword, operands, extension: false }
}

const fn extension(code: u8, keyword: &'static str, operands: &'static [Kind]) -> Op {
    Op { code, keyword, operands, extension: true }
}

/// The most fighters a list of characters holds: the party's records.
pub const MAX_FIGHTERS: usize = 9;
/// The byte that ends a list of characters.
pub const CHARACTERS_END: u8 = 0xFF;
/// The highest character id of a list of characters.
pub const LAST_CHARACTER: u32 = 11;

/// Every command, in opcode order: `$00` to `$3B`, then `$40` to `$50`, then `$5D` to `$61`.
pub const OPS: &[Op] = &[
    op(0x00, "start", &[]),
    op(0x01, "end", &[]),
    op(0x02, "picture", &[Byte]),
    op(0x03, "object", &[Object, Word, Word]),
    op(0x04, "move", &[Byte, Byte]),
    op(0x05, "text", &[Message]),
    op(0x06, "sound", &[Sound]),
    op(0x07, "music", &[Sound]),
    op(0x08, "nop", &[]),
    op(0x09, "nop9", &[]),
    op(0x0A, "nopa", &[]),
    op(0x0B, "ifflag", &[Flag, Label]),
    op(0x0C, "setflag", &[Flag]),
    op(0x0D, "clrflag", &[Flag]),
    op(0x0E, "sprite", &[Byte, Byte, Word, Word]),
    op(0x0F, "move2", &[Byte, Byte]),
    op(0x10, "wait", &[Byte]),
    op(0x11, "battle", &[Group, Byte, Label]),
    op(0x12, "jump", &[Label]),
    op(0x13, "poke", &[Address, Byte]),
    op(0x14, "screen14", &[]),
    op(0x15, "copyobj", &[Object, Byte]),
    op(0x16, "redraw", &[]),
    op(0x17, "camera", &[Byte]),
    op(0x18, "screen18", &[]),
    op(0x19, "place", &[Word, Word]),
    op(0x1A, "zero", &[Address]),
    op(0x1B, "effect", &[Byte]),
    op(0x1C, "addmember", &[Character, Byte]),
    op(0x1D, "portrait", &[Byte, Byte, Byte]),
    op(0x1E, "fxsetup", &[Byte, Byte, Byte]),
    op(0x1F, "call", &[Label]),
    op(0x20, "return", &[]),
    op(0x21, "mode", &[Byte]),
    op(0x22, "savepos", &[]),
    op(0x23, "restpos", &[]),
    op(0x24, "fx", &[Byte, Byte]),
    op(0x25, "call2", &[Label]),
    op(0x26, "return2", &[]),
    op(0x27, "camera2", &[Byte]),
    op(0x28, "fade", &[Byte]),
    op(0x29, "tomode", &[Byte]),
    op(0x2A, "rmobj", &[Object]),
    op(0x2B, "join", &[Character]),
    op(0x2C, "gomap", &[Byte, Map, Word, Word]),
    op(0x2D, "screen2d", &[]),
    op(0x2E, "scene", &[Byte]),
    op(0x2F, "inc", &[Address]),
    op(0x30, "battle2", &[Label]),
    op(0x31, "party", &[]),
    op(0x32, "start2", &[]),
    extension(0x33, "flagx.set", &[ExtFlag]),
    extension(0x34, "flagx.clear", &[ExtFlag]),
    extension(0x35, "flagx.if", &[ExtFlag, Label]),
    extension(0x36, "battle.with", &[Characters, Group, Label]),
    extension(0x37, "item.give", &[Item]),
    extension(0x38, "chapter.end", &[]),
    extension(0x39, "battle.fleeable", &[Group, Byte, Label]),
    extension(0x3A, "unit.set", &[Character, Byte]),
    extension(0x3B, "fly.to", &[Word, Word]),
    // The story battles and their objectives. `$3C` to `$3F` are left free.
    extension(0x40, "battle.hold", &[Byte]),
    extension(0x41, "battle.until", &[Byte]),
    extension(0x42, "battle.lose", &[Group, Byte, Label, Label]),
    extension(0x43, "battle.with.lose", &[Characters, Group, Label, Label]),
    // The scene stills.
    extension(0x44, "still", &[Still, Pan]),
    extension(0x45, "still.off", &[]),
    // The heart virus and an objective on one enemy of the next story battle.
    extension(0x46, "battle.drain", &[Character, Byte]),
    extension(0x47, "battle.until.enemy", &[Byte, Byte]),
    // A member leaves the party.
    extension(0x48, "leave", &[Character]),
    // A member becomes the stronger unit of a fusion, for good.
    extension(0x49, "unit.fuse", &[Character, Byte]),
    // Every member of the party is back at full HP and KI.
    extension(0x4A, "party.restore", &[]),
    // The chapter is completed and the party plays on.
    extension(0x4B, "chapter.complete", &[]),
    // The music of the scene from here on (`crate::music`).
    extension(0x4C, "theme", &[Theme]),
    // One entry of an object leaves the item list.
    extension(0x4D, "item.take", &[Item]),
    // Room in the item list for a gift, else the label.
    extension(0x4E, "item.room", &[Byte, Label]),
    // The character starts the next battle as a Super Saiyan (`super_saiyan_card`).
    extension(0x4F, "saiyan.next", &[Character]),
    // The gravity capsule: the selector, then the trial.
    extension(0x50, "gravity", &[Label, Label]),
    // An enemy of the battle in progress becomes another unit (`next_form` of the tables made at a scene's request).
    extension(0x54, "battle.form", &[Byte, Byte]),
    // One trial of a ladder of the pack: the ladder, the trial (from 1), the won and lost labels.
    extension(0x56, "trial", &[Byte, Byte, Label, Label]),
    // The interludes of a story battle: a scene played inside it when its trigger holds, and the commands only such a scene
    // uses (the HP and KI of a fighter to a share of the maximum, the end of the battle).
    extension(0x59, "battle.interlude", &[Byte, Trigger, Byte, Byte]),
    extension(0x5A, "battle.hp", &[Side, Byte, Byte]),
    extension(0x5B, "battle.ki", &[Side, Byte, Byte]),
    extension(0x5C, "battle.end", &[Outcome]),
    // The party of the moment: the party is put aside and these characters are the party, then it comes back.
    extension(0x5D, "party.set", &[Characters]),
    extension(0x5E, "party.back", &[]),
    // A unit that is nobody's fights with the chosen fighters of the next battle.
    extension(0x5F, "battle.guest", &[Byte]),
    // A choice among the `jump`s that follow: the message, and how many they are.
    extension(0x60, "choose", &[Message, Byte]),
    // Zeni found: added to the party's money.
    extension(0x61, "zeni.give", &[Byte]),
];

/// The command with opcode `code`, `None` for a code no command has.
#[must_use]
pub fn by_code(code: u8) -> Option<&'static Op> {
    OPS.iter().find(|op| op.code == code)
}

/// The command with keyword `keyword`, `None` for any other word.
#[must_use]
pub fn by_keyword(keyword: &str) -> Option<&'static Op> {
    OPS.iter().find(|op| op.keyword == keyword)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The operand bytes of each opcode `$00` to `$32` in `tools/re/scenes.py` (its `OPS` table).
    const SCENES_PY_OPERAND_BYTES: [usize; 51] = [
        0, 0, 1, 5, 2, 2, 1, 1, 0, 0, 0, 3, 1, 1, 6, 2, 1, 4, 2, 3, 0, 2, 0, 1, 0, 4, 2, 1, 2, 3,
        3, 2, 0, 1, 0, 0, 2, 2, 0, 1, 1, 1, 1, 1, 6, 0, 1, 2, 2, 0, 0,
    ];

    #[test]
    fn every_opcode_is_in_the_table_once_and_the_extensions_come_last() {
        for code in (0..=0x3B_u8).chain(0x40..=0x50).chain([0x56]) {
            let op = by_code(code).unwrap_or_else(|| panic!("opcode {code:02X}"));
            assert_eq!(op.code, code);
            assert_eq!(op.extension, code >= 0x33, "opcode {code:02X}");
        }
        assert!(by_code(0x3C).is_none() && by_code(0x51).is_none());
        assert_eq!(OPS.iter().filter(|op| op.code < 0x40).count(), 0x3C);
        assert_eq!(OPS.iter().filter(|op| op.code <= 0x50).count(), 0x3C + 17);
        assert_eq!(
            OPS.len(),
            0x3C + 28,
            "and `battle.form`, `trial`, the interludes' four, the three of the party of the moment, `choose` and `zeni.give`"
        );
        let mut codes: Vec<u8> = OPS.iter().map(|op| op.code).collect();
        codes.dedup();
        assert_eq!(codes.len(), OPS.len(), "an opcode is shared");
        assert!(codes.is_sorted(), "the table is in opcode order");
    }

    #[test]
    fn the_original_commands_have_the_lengths_of_the_scripts_decompiler() {
        assert_eq!(SCENES_PY_OPERAND_BYTES.len(), 51);
        for (code, &bytes) in SCENES_PY_OPERAND_BYTES.iter().enumerate() {
            let op = by_code(code as u8).unwrap();
            assert_eq!(op.length(), 1 + bytes, "opcode {code:02X} ({})", op.keyword);
        }
    }

    #[test]
    fn every_keyword_names_one_command_and_the_extensions_have_three_lengths() {
        let mut keywords: Vec<&str> = OPS.iter().map(|op| op.keyword).collect();
        keywords.sort_unstable();
        keywords.dedup();
        assert_eq!(keywords.len(), OPS.len(), "a keyword is shared");
        assert_eq!(by_keyword("nop9").map(|op| op.code), Some(0x09));
        assert_eq!(by_keyword("start2").map(|op| op.code), Some(0x32));
        assert_eq!(by_keyword("start").map(|op| op.code), Some(0x00));
        assert_eq!(by_keyword("flagx.if").map(Op::length), Some(5));
        assert_eq!(by_keyword("flagx.set").map(Op::length), Some(3));
        assert_eq!(by_keyword("no such word"), None);
    }

    #[test]
    fn the_chapter_commands_are_the_three_after_the_extended_flags() {
        let named = |word| by_keyword(word).map(|op| (op.code, op.operands, op.extension));
        assert_eq!(named("battle.with"), Some((0x36, &[Characters, Group, Label][..], true)));
        assert_eq!(named("item.give"), Some((0x37, &[Item][..], true)));
        assert_eq!(named("chapter.end"), Some((0x38, &[][..], true)));
        // A list of characters is at least one and its end byte.
        assert_eq!(by_keyword("battle.with").map(Op::length), Some(6));
        assert_eq!(by_keyword("item.give").map(Op::length), Some(2));
    }

    #[test]
    fn the_story_battle_commands_are_the_four_from_40() {
        let named = |word| by_keyword(word).map(|op| (op.code, op.operands, op.extension));
        assert_eq!(named("battle.hold"), Some((0x40, &[Byte][..], true)));
        assert_eq!(named("battle.until"), Some((0x41, &[Byte][..], true)));
        assert_eq!(named("battle.lose"), Some((0x42, &[Group, Byte, Label, Label][..], true)));
        assert_eq!(
            named("battle.with.lose"),
            Some((0x43, &[Characters, Group, Label, Label][..], true))
        );
    }

    #[test]
    fn the_drain_and_the_objective_on_one_enemy_are_46_and_47() {
        let named = |word| by_keyword(word).map(|op| (op.code, op.operands, op.extension));
        assert_eq!(named("battle.drain"), Some((0x46, &[Character, Byte][..], true)));
        assert_eq!(named("battle.until.enemy"), Some((0x47, &[Byte, Byte][..], true)));
    }

    #[test]
    fn gravity_is_50_and_takes_its_won_and_lost_labels() {
        let named = by_keyword("gravity").map(|op| (op.code, op.operands, op.extension));
        assert_eq!(named, Some((0x50, &[Label, Label][..], true)));
    }

    #[test]
    fn the_party_of_the_moment_is_5d_and_5e_and_the_guest_5f() {
        let named = |word| by_keyword(word).map(|op| (op.code, op.operands, op.extension));
        assert_eq!(named("party.set"), Some((0x5D, &[Characters][..], true)));
        assert_eq!(named("party.back"), Some((0x5E, &[][..], true)));
        assert_eq!(named("battle.guest"), Some((0x5F, &[Byte][..], true)));
        assert_eq!(by_keyword("party.set").map(Op::length), Some(3));
    }

    #[test]
    fn choose_is_60_and_takes_a_message_and_its_rows_and_a_jump_is_three_bytes() {
        let named = by_keyword("choose").map(|op| (op.code, op.operands, op.extension));
        assert_eq!(named, Some((0x60, &[Message, Byte][..], true)));
        // The runtime skips this much for each row not chosen.
        assert_eq!(by_keyword("jump").map(Op::length), Some(3));
    }

    #[test]
    fn zeni_give_is_61_and_takes_a_byte() {
        let op = by_keyword("zeni.give").unwrap();
        assert_eq!((op.code, op.operands, op.length()), (0x61, &[Byte][..], 2));
    }

    #[test]
    fn leave_is_48() {
        let leave = by_keyword("leave").unwrap();
        assert_eq!((leave.code, leave.operands, leave.extension), (0x48, &[Character][..], true));
    }

    #[test]
    fn unit_fuse_is_49() {
        let fuse = by_keyword("unit.fuse").unwrap();
        assert_eq!(
            (fuse.code, fuse.operands, fuse.extension),
            (0x49, &[Character, Byte][..], true)
        );
        assert_eq!(fuse.length(), 3);
    }

    #[test]
    fn item_take_is_4d_with_the_operand_of_item_give() {
        let take = by_keyword("item.take").unwrap();
        assert_eq!((take.code, take.operands, take.extension), (0x4D, &[Item][..], true));
        assert_eq!(take.length(), 2);
    }

    #[test]
    fn the_battle_commands_end_in_their_won_label() {
        assert_eq!(by_code(0x11).unwrap().operands, [Group, Byte, Label]);
        assert_eq!(by_code(0x30).unwrap().operands, [Label]);
        // The battle whose enemies may flee takes `battle`'s operands: the game reads them as its own.
        assert_eq!(
            by_keyword("battle.fleeable").unwrap().operands,
            by_code(0x11).unwrap().operands
        );
        assert_eq!(by_code(0x0B).unwrap().operands, [Flag, Label]);
    }

    #[test]
    fn battle_form_takes_an_enemy_slot_and_a_unit() {
        let op = by_keyword("battle.form").unwrap();
        assert_eq!((op.code, op.extension, op.length()), (0x54, true, 3));
        assert_eq!(by_code(0x54).unwrap().keyword, "battle.form");
    }

    #[test]
    fn the_interlude_commands_are_59_to_5c() {
        let named = |word| by_keyword(word).map(|op| (op.code, op.operands, op.length()));
        assert_eq!(named("battle.interlude"), Some((0x59, &[Byte, Trigger, Byte, Byte][..], 5)));
        assert_eq!(named("battle.hp"), Some((0x5A, &[Side, Byte, Byte][..], 4)));
        assert_eq!(named("battle.ki"), Some((0x5B, &[Side, Byte, Byte][..], 4)));
        assert_eq!(named("battle.end"), Some((0x5C, &[Outcome][..], 2)));
        assert_eq!((Trigger.max(), Side.max(), Outcome.max()), (5, 1, 1));
    }
}
