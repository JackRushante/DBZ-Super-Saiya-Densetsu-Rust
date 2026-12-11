//! The assembler: a scene file into the bytes of its script, at base 0, with the offset of each label word
//! for [`relocate`] to add the script's base to. A label is its offset from the start of the scene, and a
//! number in a label operand is an offset as well, so the two mean the same thing.

use super::SceneError;
use super::ast::{DeclarationKind, Item, Operand, Source};
use super::names::{Names, Symbol};
use super::ops::{self, CHARACTERS_END, Kind, LAST_CHARACTER, MAX_FIGHTERS, Op};
use super::parser;
use super::{interludes, objectives};
use crate::still::Pan;

/// An assembled script: its bytes, at base 0, and where its label words are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assembled {
    /// The opcodes and operands, in order.
    pub bytes: Vec<u8>,
    /// The offset into `bytes` of the low byte of each label word. [`relocate`] adds the base to them.
    pub relocs: Vec<usize>,
}

impl Assembled {
    /// The commands of the script in order: each with the bytes of its operands. A script this module assembled
    /// holds whole commands only; the walk stops at any other byte.
    pub fn commands(&self) -> impl Iterator<Item = (&'static Op, &[u8])> {
        let mut at = 0;
        std::iter::from_fn(move || {
            let op = ops::by_code(*self.bytes.get(at)?)?;
            let mut end = at + op.length();
            // A list of characters, the first operand where there is one, ends at its end byte.
            if op.operands.first() == Some(&Kind::Characters) {
                let more = self.bytes.get(at + 2..)?.iter().position(|&b| b == CHARACTERS_END)?;
                end += more;
            }
            let operands = self.bytes.get(at + 1..end)?;
            at = end;
            Some((op, operands))
        })
    }
}

/// Assembles the scene file `text` into its script (see the module documentation).
///
/// # Errors
///
/// The first error of the text, with its line and column: a line that is not valid (see the parser), a name
/// that is defined twice or is not known, a name used for the wrong kind of operand, a number that does not fit
/// its operand, or a label past the 65 535th byte.
pub fn assemble(text: &str) -> Result<Assembled, SceneError> {
    let source = parser::parse(text)?;
    let names = declare(&source)?;
    objectives::check_places(&source)?;
    interludes::check_count(&source)?;
    let mut bytes = Vec::new();
    let mut relocs = Vec::new();
    for item in &source.items {
        let Item::Command { op, operands, line, .. } = item else { continue };
        bytes.push(op.code);
        let start = bytes.len();
        for (index, (&kind, operand)) in op.operands.iter().zip(operands).enumerate() {
            if kind == Kind::Characters {
                bytes.extend(characters(operand, &names, *line)?);
                bytes.push(CHARACTERS_END);
                continue;
            }
            let value = value(kind, operand, &names, *line)?;
            objectives::check_number(op, index, value, operand, *line)?;
            if kind == Kind::Label {
                relocs.push(bytes.len());
            }
            if kind.size() == 1 {
                bytes.push(value as u8);
            } else {
                bytes.extend_from_slice(&(value as u16).to_le_bytes());
            }
        }
        interludes::check_numbers(op, &bytes[start..], operands, *line)?;
    }
    Ok(Assembled { bytes, relocs })
}

/// Adds `base` to each label word of a script: `relocs` are the offsets [`assemble`] gives, and the words
/// become absolute addresses in the bank that `base` names (its low 16 bits).
///
/// # Panics
///
/// If an offset in `relocs` is not the start of a word inside `bytes`.
pub fn relocate(bytes: &mut [u8], relocs: &[usize], base: u16) {
    for &at in relocs {
        let value = u16::from_le_bytes([bytes[at], bytes[at + 1]]).wrapping_add(base);
        bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }
}

/// The names of the file: its declarations, then its labels, each at its offset in the script.
fn declare(source: &Source) -> Result<Names, SceneError> {
    let mut names = Names::default();
    for declaration in &source.declarations {
        let symbol = match declaration.kind {
            DeclarationKind::Flag => Symbol::Flag(declaration.value),
            DeclarationKind::Const => Symbol::Const(declaration.value),
        };
        names.define(&declaration.name, symbol, declaration.line, declaration.column)?;
    }
    let mut offset = 0_usize;
    for item in &source.items {
        match item {
            Item::Label { name, line, column } => {
                if offset > 0xFFFF {
                    return Err(SceneError::at(
                        *line,
                        *column,
                        "the label is past the 65535th byte of the scene",
                    ));
                }
                names.define(name, Symbol::Label(offset), *line, *column)?;
            }
            Item::Command { op, operands, .. } => {
                // A list of characters is a byte each past the smallest length's one.
                let more: usize = operands
                    .iter()
                    .map(|operand| match operand {
                        Operand::List { items, .. } => items.len() - 1,
                        _ => 0,
                    })
                    .sum();
                offset += op.length() + more;
            }
        }
    }
    Ok(names)
}

/// The characters of a list: each 0 to 11, no one twice, at most nine (the party's records).
fn characters(operand: &Operand, names: &Names, line: usize) -> Result<Vec<u8>, SceneError> {
    let Operand::List { items, column } = operand else {
        return Err(SceneError::whole("a list of characters is expected"));
    };
    if items.len() > MAX_FIGHTERS {
        return Err(SceneError::at(
            line,
            *column,
            format!("a list takes at most {MAX_FIGHTERS} characters, the party's records"),
        ));
    }
    let mut found: Vec<u8> = Vec::with_capacity(items.len());
    for item in items {
        let id = value(Kind::Character, item, names, line)?;
        let (Operand::Number { column, .. }
        | Operand::Name { column, .. }
        | Operand::List { column, .. }) = item;
        if id > LAST_CHARACTER {
            return Err(SceneError::at(
                line,
                *column,
                format!("{id} is not a character (0 to {LAST_CHARACTER})"),
            ));
        }
        if found.contains(&(id as u8)) {
            return Err(SceneError::at(line, *column, format!("character {id} is listed twice")));
        }
        found.push(id as u8);
    }
    Ok(found)
}

/// The value of an operand of `kind`: a number as written, or what a name stands for, checked to fit.
fn value(kind: Kind, operand: &Operand, names: &Names, line: usize) -> Result<u32, SceneError> {
    match operand {
        Operand::List { column, .. } => {
            Err(SceneError::at(line, *column, "a list is not expected here"))
        }
        Operand::Number { value, column } => fits(kind, *value, &value.to_string(), line, *column),
        Operand::Name { name, column } => {
            let column = *column;
            if kind == Kind::Pan
                && let Some(pan) = Pan::from_word(name)
            {
                return Ok(pan as u32);
            }
            let words: &[&str] = match kind {
                Kind::Trigger => &ops::TRIGGERS,
                Kind::Side => &ops::SIDES,
                Kind::Outcome => &ops::OUTCOMES,
                _ => &[],
            };
            if let Some(index) = words.iter().position(|word| word == name) {
                return Ok(index as u32);
            }
            if kind == Kind::Theme {
                let theme = match name.as_str() {
                    "off" => Some(crate::music::OFF),
                    "auto" => Some(crate::music::NONE),
                    word => crate::music::code(word).filter(|&code| code != crate::music::TITLE),
                };
                if let Some(theme) = theme {
                    return Ok(u32::from(theme));
                }
            }
            match names.get(name) {
                None => Err(SceneError::at(
                    line,
                    column,
                    format!(
                        "unknown name `{name}`: it is not a label, a flag or a constant of this file"
                    ),
                )),
                Some(Symbol::Label(offset)) if kind == Kind::Label => {
                    fits(kind, offset as u32, &format!("`{name}`"), line, column)
                }
                Some(Symbol::Label(_)) => Err(SceneError::at(
                    line,
                    column,
                    format!("`{name}` is a label: only a label operand takes a label"),
                )),
                Some(Symbol::Flag(value)) if matches!(kind, Kind::Flag | Kind::ExtFlag) => {
                    fits(kind, value, &format!("`{name}` ({value})"), line, column)
                }
                Some(Symbol::Flag(_)) => Err(SceneError::at(
                    line,
                    column,
                    format!("`{name}` is a flag: only a flag operand takes a flag"),
                )),
                Some(Symbol::Const(value)) => {
                    fits(kind, value, &format!("`{name}` ({value})"), line, column)
                }
            }
        }
    }
}

/// `value` when it fits an operand of `kind`, else the error that says so (`subject` names the value).
fn fits(
    kind: Kind,
    value: u32,
    subject: &str,
    line: usize,
    column: usize,
) -> Result<u32, SceneError> {
    if value > kind.max() {
        Err(SceneError::at(
            line,
            column,
            format!("{subject} does not fit {} (0 to {})", kind.describe(), kind.max()),
        ))
    } else {
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::ops::OPS;

    fn error(text: &str) -> SceneError {
        assemble(text).expect_err("the text should not assemble")
    }

    fn at(error: &SceneError, line: usize, column: usize) {
        assert_eq!((error.line, error.column), (line, column), "{error}");
    }

    #[test]
    fn every_opcode_assembles_to_its_length() {
        for op in OPS {
            let operands: Vec<&str> = op.operands.iter().map(|_| "1").collect();
            // An interlude plays a pack's scene, and its trigger `enemies` takes nothing more.
            let operands =
                if op.keyword == "battle.interlude" { vec!["90", "1", "1", "0"] } else { operands };
            let line = if operands.is_empty() {
                format!("    {}", op.keyword)
            } else {
                format!("    {} {}", op.keyword, operands.join(", "))
            };
            // An objective stands before a battle, which is not part of what is measured.
            let objective = matches!(
                op.keyword,
                "battle.hold"
                    | "battle.until"
                    | "battle.until.enemy"
                    | "battle.drain"
                    | "battle.guest"
                    | "battle.interlude"
            );
            let after = if objective { "    battle.with.lose 1, 1, 1, 1\n" } else { "" };
            let text = format!("scene every:\n{line}\n{after}");
            let mut assembled = assemble(&text).unwrap_or_else(|e| panic!("{}: {e}", op.keyword));
            if objective {
                assembled.bytes.truncate(op.length());
                assembled.relocs.clear();
            }
            assert_eq!(assembled.bytes.len(), op.length(), "{}", op.keyword);
            assert_eq!(assembled.bytes[0], op.code, "{}", op.keyword);
            let labels = op.operands.iter().filter(|&&kind| kind == Kind::Label).count();
            assert_eq!(assembled.relocs.len(), labels, "{}", op.keyword);
        }
    }

    #[test]
    fn a_story_battle_assembles_with_its_two_labels_and_its_objectives() {
        let text = "scene fight:
    battle.hold 3
    battle.until 40
    battle.lose 112, $00, won, lost
    battle.with.lose 1 0, 113, won, lost
won:
    end
lost:
    end
";
        let assembled = assemble(text).unwrap();
        assert_eq!(
            assembled.bytes,
            [
                0x40, 3, 0x41, 40, 0x42, 112, 0, 20, 0, 21, 0, 0x43, 1, 0, 0xFF, 113, 20, 0, 21, 0,
                0x01, 0x01
            ]
        );
        assert_eq!(assembled.relocs, [7, 9, 16, 18]);
        let walked: Vec<&str> = assembled.commands().map(|(op, _)| op.keyword).collect();
        assert_eq!(
            walked,
            ["battle.hold", "battle.until", "battle.lose", "battle.with.lose", "end", "end"]
        );
    }

    #[test]
    fn an_objective_stands_right_before_a_battle_it_can_end() {
        let scene = |body: &str| {
            format!(
                "scene s:
{body}here:
    end
"
            )
        };
        // `until` ends a battle as won, which every story fight has a label for.
        for battle in [
            "battle 1, 0, here",
            "battle.with 0, 1, here",
            "battle.lose 1, 0, here, here",
            "battle.with.lose 0, 1, here, here",
        ] {
            assemble(&scene(&format!(
                "    battle.until 50
    {battle}
"
            )))
            .unwrap();
        }
        // `hold` ends it as lost: only a battle with a lost label takes it.
        assemble(&scene(
            "    battle.hold 1
    battle.with.lose 0, 1, here, here
",
        ))
        .unwrap();
        for body in [
            "    battle.hold 2
    battle 1, 0, here
",
            "    battle.hold 2
    battle.with 0, 1, here
",
            "    battle.hold 2
    battle.until 5
    battle 1, 0, here
",
            "    battle.until 50
    battle.fleeable 1, 0, here
",
            "    battle.until 50
    wait 1
    battle 1, 0, here
",
            "    battle.until 50
between:
    battle 1, 0, here
",
            "    battle.until 50
",
        ] {
            let refused = error(&scene(body));
            assert_eq!((refused.line, refused.column), (2, 5), "{body}: {refused}");
            assert!(refused.message.contains("right before"), "{refused}");
        }
        assert!(
            error(
                "scene s:
    battle.until 50
"
            )
            .message
            .contains("right before")
        );
    }

    #[test]
    fn the_numbers_of_an_objective_are_checked() {
        let bad = |line: &str| {
            error(&format!(
                "scene s:
    {line}
    battle.lose 1, 0, 0, 0
"
            ))
            .to_string()
        };
        assert!(bad("battle.hold 0").contains("1 to 255"));
        assert!(bad("battle.until 0").contains("1 to 99"));
        assert!(bad("battle.until 100").contains("1 to 99"));
    }

    #[test]
    fn item_take_takes_an_object() {
        let assembled = assemble(
            "scene s:
    item.take 43
    end
",
        )
        .unwrap();
        assert_eq!(assembled.bytes, [0x4D, 43, 0x01]);
    }

    #[test]
    fn party_restore_takes_no_operand() {
        let assembled = assemble(
            "scene s:
    party.restore
    end
",
        )
        .unwrap();
        assert_eq!(assembled.bytes, [0x4A, 0x01]);
        assert!(
            error(
                "scene s:
    party.restore 1
    end
"
            )
            .to_string()
            .contains("party.restore")
        );
    }

    #[test]
    fn unit_fuse_takes_a_character_and_a_unit() {
        let assembled =
            assemble("const piccolo = 2\nscene s:\n    unit.fuse piccolo, 108\n    end\n").unwrap();
        assert_eq!(assembled.bytes, [0x49, 2, 108, 0x01]);
        assert!(error("scene s:\n    unit.fuse 2\n    end\n").to_string().contains("unit.fuse"));
    }

    #[test]
    fn until_takes_an_enemy_and_drain_a_character_and_both_stand_before_their_battle() {
        let text = "const virus = 1
scene fight:
    battle.drain virus, 15
    battle.until 40, 2
    battle.lose 112, $00, won, lost
won:
    end
lost:
    end
";
        let assembled = assemble(text).unwrap();
        assert_eq!(&assembled.bytes[..9], [0x46, 1, 15, 0x47, 40, 2, 0x42, 112, 0]);
        let scene = |body: &str| {
            format!(
                "scene s:
{body}here:
    end
"
            )
        };
        // The drain goes where `hold` goes: a battle with a lost label.
        assemble(&scene(
            "    battle.drain 1, 10
    battle.with.lose 0, 1, here, here
",
        ))
        .unwrap();
        let refused = error(&scene(
            "    battle.drain 1, 10
    battle 1, 0, here
",
        ));
        assert!(refused.message.contains("right before"), "{refused}");
        let refused = error(&scene(
            "    battle.until 50, 1
    battle.fleeable 1, 0, here
",
        ));
        assert!(refused.message.contains("right before"), "{refused}");
        // `until` with an enemy takes the objectives of a battle that `until` takes.
        assemble(&scene(
            "    battle.until 50, 0
    battle 1, 0, here
",
        ))
        .unwrap();
    }

    #[test]
    fn the_numbers_of_the_drain_and_of_the_enemy_are_checked() {
        let bad = |line: &str| {
            error(&format!(
                "scene s:
    {line}
    battle.lose 1, 0, 0, 0
"
            ))
            .to_string()
        };
        assert!(bad("battle.drain 1, 0").contains("1 to 100"));
        assert!(bad("battle.drain 1, 101").contains("1 to 100"));
        assert!(bad("battle.drain 12, 10").contains("0 to 11"));
        assert!(bad("battle.until 50, 5").contains("0 to 4"));
        assert!(bad("battle.until 100, 1").contains("1 to 99"));
        assert!(bad("battle.until 50, 1, 2").contains("takes 1 operand"));
    }

    #[test]
    fn the_chapter_commands_assemble_with_a_list_of_characters() {
        let text = "const trunks = 9
scene fight:
                        battle.with trunks 0, 112, won
                        item.give 40
                    won:
                        chapter.end
";
        let assembled = assemble(text).unwrap();
        // The characters in order, $FF, the group, the label of the won battle.
        assert_eq!(assembled.bytes, [0x36, 9, 0, 0xFF, 112, 0x09, 0x00, 0x37, 40, 0x38]);
        assert_eq!(assembled.relocs, [5]);
        let walked: Vec<(&str, &[u8])> =
            assembled.commands().map(|(op, operands)| (op.keyword, operands)).collect();
        assert_eq!(
            walked,
            [
                ("battle.with", &[9, 0, 0xFF, 112, 0x09, 0x00][..]),
                ("item.give", &[40][..]),
                ("chapter.end", &[][..]),
            ]
        );
        assert_eq!(
            assemble(
                "scene one:
    battle.with 1, 2, 0
"
            )
            .unwrap()
            .bytes
            .len(),
            6
        );
    }

    #[test]
    fn a_list_of_characters_is_checked_and_only_battle_with_takes_one() {
        let bad = |line: &str| {
            error(&format!(
                "scene s:
    {line}
"
            ))
            .to_string()
        };
        assert!(bad("battle.with 12, 112, 0").contains("0 to 11"));
        assert!(bad("battle.with 1 1, 112, 0").contains("twice"));
        assert!(bad("battle.with 0 1 2 3 4 5 6 7 8 9, 112, 0").contains("at most 9"));
        assert!(bad("battle.with , 112, 0").contains("expected an operand"));
        assert!(bad("wait 1 2").contains("expected a comma"));
    }

    #[test]
    fn the_party_of_the_moment_assembles_and_checks_its_list() {
        let assembled = assemble(
            "scene alone:
    party.set 2
    party.set 8 1 0
    party.back
    end
",
        )
        .unwrap();
        assert_eq!(assembled.bytes, [0x5D, 2, 0xFF, 0x5D, 8, 1, 0, 0xFF, 0x5E, 0x01]);
        let walked: Vec<&str> = assembled.commands().map(|(op, _)| op.keyword).collect();
        assert_eq!(walked, ["party.set", "party.set", "party.back", "end"]);
        let bad = |line: &str| {
            error(&format!(
                "scene s:
    {line}
    end
"
            ))
            .to_string()
        };
        assert!(bad("party.set 12").contains("0 to 11"));
        assert!(bad("party.set 1 1").contains("twice"));
        assert!(bad("party.set 0 1 2 3 4 5 6 7 8 9").contains("at most 9"));
        assert!(
            assemble(
                "scene s:
    party.set 0 1 2 3 4 5 6 7 8
    end
"
            )
            .is_ok(),
            "nine"
        );
        assert!(bad("party.back 1").contains("takes 0 operands"));
    }

    #[test]
    fn a_guest_goes_right_before_a_battle_of_chosen_fighters() {
        let assembled = assemble(
            "scene satan:
    battle.guest 127
    battle.hold 3
    battle.with.lose 1, 140, won, won
won:
    battle.guest 60
    battle.with 1, 140, won
    end
",
        )
        .unwrap();
        assert_eq!(assembled.bytes[..2], [0x5F, 127]);
        let bad = |text: &str| {
            error(&format!(
                "scene s:
{text}    end
"
            ))
            .to_string()
        };
        assert!(
            bad("    battle.guest 60
    battle 140, 0, 0
")
            .contains("right before")
        );
        assert!(
            bad("    battle.guest 60
")
            .contains("right before")
        );
        assert!(
            bad("    battle.guest 128
    battle.with 1, 140, 0
")
            .contains("0 to 127")
        );
    }

    #[test]
    fn forward_and_backward_labels_are_offsets_from_the_start() {
        let text = "scene loop_test:\n\
                    start_here:\n\
                    \x20   wait $02\n\
                    \x20   jump later\n\
                    back:\n\
                    \x20   ifflag 3, start_here\n\
                    \x20   end\n\
                    later:\n\
                    \x20   jump back\n";
        let assembled = assemble(text).unwrap();
        assert_eq!(
            assembled.bytes,
            [0x10, 0x02, 0x12, 0x0A, 0x00, 0x0B, 0x03, 0x00, 0x00, 0x01, 0x12, 0x05, 0x00]
        );
        assert_eq!(assembled.relocs, [3, 7, 11]);
        let mut bytes = assembled.bytes;
        relocate(&mut bytes, &assembled.relocs, 0x8000);
        assert_eq!(&bytes[3..5], &[0x0A, 0x80], "later is at $800A");
        assert_eq!(&bytes[7..9], &[0x00, 0x80], "start_here is at $8000");
        assert_eq!(&bytes[11..13], &[0x05, 0x80], "back is at $8005");
    }

    #[test]
    fn constants_and_flags_stand_for_their_numbers() {
        let text = "flag met = 3\nconst amount = $10\nscene constants:\n    setflag met\n    wait amount\n    poke 0, amount\n";
        assert_eq!(assemble(text).unwrap().bytes, [0x0C, 3, 0x10, 0x10, 0x13, 0x00, 0x00, 0x10]);
    }

    #[test]
    fn a_line_that_is_not_valid_names_its_line_and_column() {
        let unknown = error("scene x:\n    jmp 3\n");
        at(&unknown, 2, 5);
        assert!(unknown.message.contains("`jmp` is not a command"), "{unknown}");
        at(&error("scene x:\n    wait 12ab\n"), 2, 10);
        let large = error("scene x:\n    wait 300\n");
        at(&large, 2, 10);
        assert!(large.message.contains("300 does not fit a byte (0 to 255)"), "{large}");
        at(&error("scene x:\n    flagx.set 2048\n"), 2, 15);
        assert!(
            error("scene x:\n    flagx.set 2048\n")
                .message
                .contains("an extended flag (0 to 2047)")
        );
        at(&error("scene x:\n    3 wait\n"), 2, 5);
        at(&error("wait 1\nscene x:\n"), 1, 1);
        let none = error("flag a = 1\n");
        at(&none, 0, 0);
        assert!(none.message.contains("no `scene <name>:` line"), "{none}");
        let twice = error("scene a:\n    end\nscene b:\n    end\n");
        at(&twice, 3, 1);
        assert!(twice.message.contains("one scene"), "{twice}");
        let late = error("scene a:\nflag b = 1\n");
        at(&late, 2, 1);
        let count = error("scene x:\n    jump\n");
        at(&count, 2, 5);
        assert!(count.message.contains("`jump` takes 1 operand, found 0"), "{count}");
    }

    #[test]
    fn an_unknown_or_duplicate_label_names_its_line_and_column() {
        let unknown = error("scene x:\n    jump nowhere\n");
        at(&unknown, 2, 10);
        assert!(unknown.message.contains("unknown name `nowhere`"), "{unknown}");
        let duplicate = error("scene x:\na:\n    end\na:\n    end\n");
        at(&duplicate, 4, 1);
        assert!(duplicate.message.contains("already defined on line 2"), "{duplicate}");
    }

    #[test]
    fn a_name_of_the_wrong_kind_is_refused_where_it_is_used() {
        let flag_as_byte = error("flag f = 2\nscene x:\n    wait f\n");
        at(&flag_as_byte, 3, 10);
        assert!(
            flag_as_byte.message.contains("only a flag operand takes a flag"),
            "{flag_as_byte}"
        );
        let label_as_flag = error("scene x:\nhere:\n    setflag here\n");
        at(&label_as_flag, 3, 13);
        assert!(
            label_as_flag.message.contains("only a label operand takes a label"),
            "{label_as_flag}"
        );
        let big_const = error("const big = 300\nscene x:\n    wait big\n");
        at(&big_const, 3, 10);
        assert!(big_const.message.contains("`big` (300) does not fit a byte"), "{big_const}");
    }

    #[test]
    fn a_still_takes_its_number_and_a_pan_by_word_or_by_number() {
        let text = "const city = 3
scene s:
    still city, left
    still 4, 4
    still.off
";
        assert_eq!(assemble(text).unwrap().bytes, [0x44, 3, 2, 0x44, 4, 4, 0x45]);
        let pans = "scene s:
    still 1, none
    still 1, right
    still 1, up
    still 1, down
    still 1, top
";
        let bytes = assemble(pans).unwrap().bytes;
        assert_eq!(bytes.chunks(3).map(|command| command[2]).collect::<Vec<_>>(), [0, 1, 3, 4, 5]);
        let bad = error(
            "scene s:
    still 1, north
",
        );
        at(&bad, 2, 14);
        assert!(bad.message.contains("unknown name `north`"), "{bad}");
        assert!(
            error(
                "scene s:
    still 1, 5
"
            )
            .message
            .contains("a pan (0 to 4)")
        );
        // The words are pans only where a pan is: elsewhere they are names like any other.
        assert_eq!(
            assemble(
                "const up = 9
scene s:
    wait up
"
            )
            .unwrap()
            .bytes,
            [0x10, 9]
        );
    }

    #[test]
    fn an_interlude_assembles_with_its_trigger_as_a_word_or_a_number() {
        let text = "scene fight:
    battle.interlude 90, enemy, 60, 0
    battle.hold 4
    battle.interlude 91, enemies, 30, 0
    battle.interlude 92, fighter, 25, 7
    battle.interlude 93, round, 3, 0
    battle.interlude 94, move, 7, 120
    battle.interlude 95, 5, 7, 121
    battle.lose 112, $00, won, won
won:
    end
";
        let assembled = assemble(text).unwrap();
        assert_eq!(
            &assembled.bytes[..32],
            [
                0x59, 90, 0, 60, 0, 0x40, 4, 0x59, 91, 1, 30, 0, 0x59, 92, 2, 25, 7, 0x59, 93, 3,
                3, 0, 0x59, 94, 4, 7, 120, 0x59, 95, 5, 7, 121
            ]
        );
    }

    #[test]
    fn the_commands_of_an_interlude_take_a_side_and_an_outcome() {
        let assembled = assemble(
            "scene inside:
    battle.hp enemy, 0, 50
    battle.ki party, 7, 0
    battle.hp party, 11, 100
    battle.end lost
    battle.end won
    end
",
        )
        .unwrap();
        assert_eq!(
            assembled.bytes,
            [0x5A, 0, 0, 50, 0x5B, 1, 7, 0, 0x5A, 1, 11, 100, 0x5C, 1, 0x5C, 0, 0x01]
        );
    }

    #[test]
    fn an_interlude_stands_right_before_a_story_battle() {
        let scene = |body: &str| assemble(&format!("scene s:\n{body}\nwon:\n    end\n"));
        assert!(
            scene("    battle.interlude 90, round, 1, 0\n    battle.with.lose 1, 2, won, won")
                .is_ok()
        );
        // A trial is a story battle too; `hold` and `drain` are not for it.
        assert!(scene("    battle.interlude 90, round, 1, 0\n    trial 1, 1, won, won").is_ok());
        assert!(scene("    battle.hold 3\n    trial 1, 1, won, won").is_err());
        for wrong in [
            "    battle.interlude 90, round, 1, 0\n    battle 2, 0, won",
            "    battle.interlude 90, round, 1, 0\n    battle.with 1, 2, won",
            "    battle.interlude 90, round, 1, 0\n    text 400\n    battle.lose 2, 0, won, won",
            "    battle.interlude 90, round, 1, 0\n    end",
        ] {
            let error = scene(wrong).expect_err(wrong).to_string();
            assert!(error.contains("goes right before the battle"), "{error}");
        }
    }

    #[test]
    fn the_numbers_of_an_interlude_are_checked_at_their_limits() {
        let line = |command: &str| {
            assemble(&format!("scene s:\n    {command}\n    battle.lose 1, 0, 0, 0\n"))
                .map(|_| ())
                .map_err(|error| error.to_string())
        };
        for good in [
            "battle.interlude 82, enemy, 1, 0",
            "battle.interlude 255, enemy, 99, 4",
            "battle.interlude 90, enemies, 99, 0",
            "battle.interlude 90, fighter, 1, 11",
            "battle.interlude 90, round, 255, 0",
            "battle.interlude 90, move, 0, 0",
            "battle.interlude 90, move_instead, 11, 255",
        ] {
            assert_eq!(line(good), Ok(()), "{good}");
        }
        for (bad, says) in [
            ("battle.interlude 81, enemy, 50, 0", "82 to 255"),
            ("battle.interlude 90, enemy, 0, 0", "1 to 99 percent"),
            ("battle.interlude 90, enemy, 100, 0", "1 to 99 percent"),
            ("battle.interlude 90, enemy, 50, 5", "0 to 4 as the enemy slot"),
            ("battle.interlude 90, enemies, 50, 1", "0 to 0"),
            ("battle.interlude 90, fighter, 50, 12", "0 to 11 as the character"),
            ("battle.interlude 90, round, 0, 0", "1 to 255 as the round"),
            ("battle.interlude 90, move, 12, 3", "0 to 11 as the character"),
            ("battle.interlude 90, sometime, 1, 0", "unknown name `sometime`"),
            ("battle.interlude 90, 6, 1, 0", "does not fit a trigger"),
        ] {
            let error = line(bad).expect_err(bad);
            assert!(error.contains(says), "{bad}: {error}");
        }
        let inside = |command: &str| {
            assemble(&format!("scene s:\n    {command}\n    end\n"))
                .map(|_| ())
                .map_err(|error| error.to_string())
        };
        for good in ["battle.hp enemy, 4, 1", "battle.ki enemy, 0, 0", "battle.hp party, 11, 100"] {
            assert_eq!(inside(good), Ok(()), "{good}");
        }
        for (bad, says) in [
            ("battle.hp enemy, 5, 50", "an enemy slot, 0 to 4"),
            ("battle.hp party, 12, 50", "a character, 0 to 11"),
            ("battle.hp enemy, 0, 0", "1 to 100 percent"),
            ("battle.ki enemy, 0, 101", "0 to 100 percent"),
            ("battle.end draw", "unknown name `draw`"),
            ("battle.hp ally, 0, 50", "unknown name `ally`"),
        ] {
            let error = inside(bad).expect_err(bad);
            assert!(error.contains(says), "{bad}: {error}");
        }
    }

    #[test]
    fn a_battle_takes_six_interludes_and_no_more() {
        let text = |count: usize| {
            let declared = "    battle.interlude 90, round, 1, 0\n".repeat(count);
            format!(
                "scene s:\n{declared}    battle.lose 1, 0, won, won\nwon:\n{declared}    battle.lose 1, 0, won, won\n"
            )
        };
        assert!(assemble(&text(6)).is_ok(), "six before each of two battles");
        let error = assemble(&text(7)).expect_err("seven").to_string();
        assert!(error.contains("at most 6 interludes"), "{error}");
    }
}
