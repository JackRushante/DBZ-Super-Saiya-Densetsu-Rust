//! The names and texts the HD menus show, read from the catalogue: the labels of `ssd-menus`, by
//! character id and by object id. The menus' faces and prices come with them.

use crate::Catalogue;
use crate::text::Name;
use crate::translation::{self, Translation};
use ssd_menus::{CharacterLabel, CommandLabel, Growth, Labels, ObjectLabel, StatusLabels};

/// The unit id the game gives the guest without a character row ([`Catalogue::guest`]) when he joins (`03:BB46`).
const GUEST_UNIT: u8 = 0x54;

/// The labels of the menus, from the catalogue. A character's face is the unit id of its party record, which the game's
/// menus use as the face index of the corner picture (`docs/re/data/menus.md`, "Corner faces"); a slot a chapter casts
/// takes the cast's face instead ([`apply_cast`]). The guest without a character row comes after the characters, at his
/// own id.
#[must_use]
pub fn labels(catalogue: &Catalogue) -> Labels {
    // The class the battle copies into the fighter's record: its unit's row of the unit table
    let class =
        |id: u8| catalogue.enemies.iter().find(|unit| unit.id == id).map(|unit| unit.unknown_00);
    let guest = CharacterLabel {
        name: plain(catalogue.guest.trimmed()),
        face: Some(GUEST_UNIT),
        class: class(GUEST_UNIT),
    };
    let characters = catalogue
        .characters
        .iter()
        .map(|character| CharacterLabel {
            name: plain(character.name.trimmed()),
            face: Some(character.unit_id),
            class: class(character.unit_id),
        })
        .chain(std::iter::once(guest))
        .collect();
    let objects = catalogue
        .items
        .iter()
        .map(|item| ObjectLabel {
            name: plain(item.name.trimmed()),
            price: item.price,
            help: item.help.iter().map(|line| plain(line.trimmed())).collect(),
            attribute: item.attribute,
            battle: item.usable_in_battle(),
            field: item.usable_on_map(),
            story: item.attribute & 0x20 != 0,
            fixed: item.attribute & 0x04 != 0,
            member: item.attribute & 0x08 != 0,
            card: item.attribute & 0x10 != 0,
            ally: catalogue.characters.iter().any(|c| c.name.trimmed() == item.name.trimmed()),
        })
        .collect();
    let mut units = Vec::new();
    for unit in &catalogue.enemies {
        set_unit(&mut units, usize::from(unit.id), plain(unit.name.trimmed()));
    }
    let (status, growth) = (status(catalogue), growth(catalogue));
    let (unit_faces, launch_failed) = (Vec::new(), String::new());
    Labels { characters, objects, status, growth, units, unit_faces, launch_failed }
}

/// The strings of the system table that message 7 shows, one after the other: the failed Launch card's (`01:ECAA`).
const LAUNCH_FAILED: (u8, [u16; 2]) = (7, [1, 2]);

/// What the original says when its Launch card fails, read from the ROM, as one line. The catalogue's labels leave it
/// empty: it is a string of the message engine, not of the catalogue's tables.
#[must_use]
pub fn launch_failed_line(rom: &[u8]) -> String {
    let (table, strings) = LAUNCH_FAILED;
    strings
        .iter()
        .filter_map(|&string| crate::engine::string_text(rom, table, string))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Puts `name` at the unit id `at`; the ids between that have no name stay empty.
fn set_unit(units: &mut Vec<String>, at: usize, name: String) {
    if units.len() <= at {
        units.resize(at + 1, String::new());
    }
    units[at] = name;
}

/// Gives the slots of a chapter's cast their name, face, class and levels in `labels`: after any translation, whose words
/// are for the original characters. The class is the one of the chapter's pack row of the slot's unit, else
/// `original_class` of the unit (the unit table's).
pub fn apply_cast(
    labels: &mut Labels,
    cast: &[ssd_mod::ImageCast],
    original_class: impl Fn(u8) -> Option<u8>,
) {
    for entry in cast {
        let slot = &entry.slot;
        let at = usize::from(slot.slot);
        if let Some(label) = labels.characters.get_mut(at) {
            label.name.clone_from(&slot.name);
            label.face = Some(slot.face);
            label.class = entry.class.or_else(|| original_class(slot.unit));
        }
        labels.unit_faces.push((slot.unit, slot.face));
        let rows = &slot.levels.rows()[..slot.levels.rows().len().min(usize::from(slot.cap))];
        let mut exp: Vec<u32> = rows.iter().map(|row| row.exp).collect();
        // A cap past the rows: the EXP of the levels the law gives, up to it.
        if let Some(anchor) = slot.levels.anchor() {
            let past = (anchor.level + 1..=slot.cap)
                .map(|level| u32::try_from(anchor.at(level).exp).unwrap_or(u32::MAX));
            exp.extend(past);
        }
        if let Some(growth) = labels.growth.get_mut(at) {
            let (mut bp, mut ki) = (0_u32, 0_u32);
            let cap = u8::try_from(rows.len()).unwrap_or(u8::MAX);
            *growth = Growth { cap, min: 1, ..Growth::default() };
            for row in rows {
                bp += row.bp;
                ki += u32::from(row.ki);
                growth.bp.push(bp);
                growth.max_ki.push(u16::try_from(ki).unwrap_or(u16::MAX));
                growth.max_hp.push(row.hp);
                growth.exp.push(row.exp);
                growth.byte_0e.push(row.tie);
            }
        }
        if let Some(levels) = labels.status.levels.get_mut(at) {
            *levels = exp;
        }
    }
}

/// `labels` with the attacks and the command lists of the data packs of the run at their ids, so that the Status screen
/// lists the techniques of a pack's units: a pack's slot replaces the original's, and the ids between that no pack gives
/// stay empty.
#[must_use]
pub fn with_pack_commands(mut labels: Labels, given: &ssd_mod::PackCommands) -> Labels {
    let status = &mut labels.status;
    for (id, item) in &given.attacks {
        let name = item.get(usize::try_from(ssd_mod::tables::ATTACK_NAME_AT).unwrap_or_default()..);
        let Some((&ki_cost, [_, tiles @ ..])) = item.first().zip(name) else { continue };
        let at = usize::from(*id);
        if status.commands.len() <= at {
            status.commands.resize(at + 1, CommandLabel::default());
        }
        let name = plain(Name::from_tiles(tiles).trimmed());
        status.commands[at] = CommandLabel { name, ki_cost };
    }
    for (unit, list) in &given.lists {
        let at = usize::from(*unit);
        if status.techniques.len() <= at {
            status.techniques.resize(at + 1, Vec::new());
        }
        status.techniques[at] = techniques(list);
    }
    for (unit, item) in &given.units {
        // The pack's name as the game reads it: its length in tiles, then the tiles.
        let Some((_, tiles)) = item.split_first() else { continue };
        let name = plain(Name::from_tiles(tiles).trimmed());
        set_unit(&mut labels.units, usize::from(*unit), name);
    }
    labels
}

/// `labels` with the new objects of the data packs of the run at their ids (the ids between that no pack gives get an
/// empty label, which no list shows). A pack object's help, name and price are its row's, its flags its attribute byte's.
#[must_use]
pub fn with_pack_objects(mut labels: Labels, objects: &[ssd_mod::PackObject]) -> Labels {
    for object in objects {
        let row = &object.row;
        let id = usize::from(row.id);
        if labels.objects.len() <= id {
            labels.objects.resize(id + 1, ObjectLabel::default());
        }
        let attribute = row.attributes;
        labels.objects[id] = ObjectLabel {
            name: row.name.clone(),
            price: row.price,
            help: row.help.clone(),
            attribute,
            battle: attribute & 0x80 != 0,
            field: attribute & 0x40 != 0,
            story: attribute & 0x20 != 0,
            fixed: attribute & 0x04 != 0,
            member: attribute & 0x08 != 0,
            card: attribute & 0x10 != 0,
            ally: false,
        };
    }
    labels
}

/// Vegeta's character id: the game never builds him below level 17 (`docs/re/data/free-progression.md`, F11).
const VEGETA: u8 = 7;
/// The lowest level of Vegeta.
const VEGETA_FLOOR: u8 = 17;

/// What each level gives each character (the save editor): the sums of the level rows, as `game::stats_at` has them, up to
/// the character's cap.
fn growth(catalogue: &Catalogue) -> Vec<Growth> {
    catalogue
        .characters
        .iter()
        .map(|character| {
            let rows =
                &character.levels[..character.levels.len().min(usize::from(character.level_cap))];
            let (mut bp, mut ki) = (0_u32, 0_u32);
            let mut out = Growth {
                cap: character.level_cap,
                min: if character.id == VEGETA { VEGETA_FLOOR } else { 1 },
                ..Growth::default()
            };
            for row in rows {
                bp += row.bp_gain;
                ki += u32::from(row.ki_gain);
                out.bp.push(bp);
                out.max_ki.push(u16::try_from(ki).unwrap_or(u16::MAX));
                out.max_hp.push(row.max_hp);
                out.exp.push(row.exp_start);
                out.byte_0e.push(row.unknown_0a);
            }
            out
        })
        .collect()
}

/// The tables of the Status screen: the commands' names and KI costs, the techniques each unit's list has, and the EXP
/// each level of a character begins at (up to the character's level cap).
fn status(catalogue: &Catalogue) -> StatusLabels {
    let commands = catalogue
        .attacks
        .iter()
        .map(|attack| CommandLabel { name: plain(attack.name.trimmed()), ki_cost: attack.ki_cost })
        .collect();
    let techniques = catalogue.enemies.iter().map(|unit| techniques(&unit.commands)).collect();
    let levels = catalogue
        .characters
        .iter()
        .map(|character| {
            // The rows up to the character's cap: the row after the last level is no level to reach.
            let reachable = character.levels.iter().take(usize::from(character.level_cap));
            reachable.map(|row| row.exp_start).collect()
        })
        .collect();
    StatusLabels { commands, techniques, levels, level_cap: None, curve: None }
}

/// The command ids of a unit's list that the original's Status page draws: the list is its slot count, then one command id
/// per slot (`docs/re/data/kaioken-bp.md`, section 3); slot 0 is the plain attack and has no line, and a blank line
/// (`$FF`) has no technique.
fn techniques(list: &[u8]) -> Vec<u8> {
    let Some((&count, rest)) = list.split_first() else { return Vec::new() };
    rest.iter().take(usize::from(count)).skip(1).copied().filter(|&id| id != 0xFF).collect()
}

/// `labels` in the words of `table` (a translation, see [`crate::translation`]): a character's name is its
/// `string:N` text, an object's name and help are its `object:N` and `help:N` texts (the help's lines at its line
/// breaks). What the table does not translate keeps its English words; the ids, faces, prices and flags never change.
/// A slot the game fills in while it runs becomes an ellipsis, as in [`plain`]; the Z of a card's value (`{FC}`, and the
/// dash between two) is spelt as in the English help.
#[must_use]
pub fn translated(labels: &Labels, table: &Translation) -> Labels {
    let words = |key: String| {
        table.text(&key).map(|text| translation::render(text, |_| "\u{2026}".to_owned()))
    };
    let mut out = labels.clone();
    for (index, character) in out.characters.iter_mut().enumerate() {
        if let Some(name) = words(format!("string:{index}")) {
            character.name = name.replace('\n', "");
        }
    }
    for (index, object) in out.objects.iter_mut().enumerate() {
        if let Some(name) = words(format!("object:{index}")) {
            object.name = name.replace('\n', "");
        }
        let key = format!("help:{index}");
        if let Some(text) = table.text(&key) {
            let text = text.replace("{FC}", "Z").replace("<43>", "-");
            let help = translation::render(&text, |_| "\u{2026}".to_owned());
            object.help = help.lines().map(str::to_owned).collect();
        }
    }
    let (strings_of, strings) = LAUNCH_FAILED;
    let failed: Vec<String> = strings
        .iter()
        .filter_map(|&string| words(translation::string_key(strings_of, u32::from(string))))
        .collect();
    if failed.len() == strings.len() {
        out.launch_failed = failed.join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
    }
    for (index, name) in out.units.iter_mut().enumerate() {
        if let Some(translated) = words(format!("unit:0x{index:02X}")) {
            *name = translated.replace('\n', "");
        }
    }
    out
}

/// Text as the HD shows it: the codes the catalogue cannot spell (the game fills them in while it
/// runs, as a card's value) become an ellipsis.
#[must_use]
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        match tail.find('>') {
            Some(end) => {
                out.push('\u{2026}');
                rest = &tail[end + 1..];
            }
            None => {
                out.push_str(tail);
                return out;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_units_techniques_are_its_slots_after_the_plain_attack_without_the_blank_lines() {
        // Six slots: the plain attack, two moves, a blank line and two more, then their attributes and factors.
        let list = [6, 0x00, 0x01, 0x38, 0xFF, 0x04, 0x05, 9, 9, 9, 9, 9, 9, 4, 0, 6, 0];
        assert_eq!(techniques(&list), [0x01, 0x38, 0x04, 0x05]);
        assert_eq!(techniques(&[]), Vec::<u8>::new());
        assert_eq!(techniques(&[1, 0x00]), Vec::<u8>::new(), "the plain attack alone has no line");
    }

    #[test]
    fn a_packs_objects_take_the_labels_of_their_ids() {
        let labels = Labels { objects: vec![ObjectLabel::default(); 40], ..Labels::default() };
        let object = ssd_mod::PackObject {
            pack: "p.pack".into(),
            row: ssd_mod::tables::ObjectRow {
                id: 42,
                name: "Armour".into(),
                attributes: 0xC8,
                price: Some(9),
                help: vec!["Wear it".into()],
                portrait: "a.png".into(),
                effect_like: 0,
                defence: None,
                exp_bonus: None,
                slow: None,
                wearer: None,
            },
            picture: Vec::new(),
        };
        let shown = with_pack_objects(labels, &[object]);
        assert_eq!(shown.objects.len(), 43);
        assert_eq!(shown.objects[41], ObjectLabel::default(), "a gap");
        let label = &shown.objects[42];
        assert_eq!((label.name.as_str(), label.price), ("Armour", Some(9)));
        assert_eq!(label.help, ["Wear it"]);
        assert_eq!(label.attribute, 0xC8);
        assert!(label.battle && label.field && label.member);
        assert!(!label.story && !label.fixed && !label.card && !label.ally);
    }

    #[test]
    fn a_packs_attacks_and_command_lists_take_the_labels_of_their_ids() {
        let command = |name: &str| CommandLabel { name: name.to_owned(), ki_cost: 1 };
        let labels = Labels {
            status: StatusLabels {
                commands: vec![command("Wave"), command("Beam")],
                techniques: vec![vec![1]; 105],
                ..StatusLabels::default()
            },
            ..Labels::default()
        };
        // An attack item: KI cost, the attack it moves like, then the name as the game reads it (`Ab`).
        let attack = vec![9, 0, 2, 0xE8, 0x07];
        // Two slots: the plain attack and the new attack.
        let list = vec![2, 0, 70, 0, 0, 4, 0, 4, 0];
        let given = ssd_mod::PackCommands {
            attacks: vec![(70, attack.clone()), (1, attack)],
            lists: vec![(107, list.clone()), (3, list)],
            shops: Vec::new(),
            shop_lines: Vec::new(),
            units: vec![(107, vec![2, 0xE8, 0x07])],
        };
        let all = with_pack_commands(labels, &given);
        assert_eq!((all.units.len(), all.units[107].as_str()), (108, "Ab"));
        let shown = all.status;
        assert_eq!(shown.commands.len(), 71);
        assert_eq!(shown.commands[70], CommandLabel { name: "Ab".into(), ki_cost: 9 });
        assert_eq!(shown.commands[1].name, "Ab", "a pack's row replaces an original attack's");
        assert_eq!(shown.commands[0], command("Wave"));
        assert_eq!(shown.commands[69], CommandLabel::default(), "a gap");
        assert_eq!(shown.techniques.len(), 108);
        assert_eq!(shown.techniques[107], [70]);
        assert_eq!(shown.techniques[3], [70], "a pack's list replaces an original unit's");
        assert_eq!(shown.techniques[106], Vec::<u8>::new(), "a gap");
        assert_eq!(shown.techniques[104], [1]);
    }

    #[test]
    fn text_codes_the_catalogue_cannot_spell_become_an_ellipsis() {
        assert_eq!(plain("Change a card's attack to <FC>"), "Change a card's attack to \u{2026}");
        assert_eq!(plain("<FA>!<FD>"), "\u{2026}!\u{2026}");
        assert_eq!(plain("Restores 25"), "Restores 25");
        assert_eq!(plain("open <FC"), "open <FC", "an unclosed code is kept as it is");
    }

    #[test]
    fn a_translation_changes_the_words_and_nothing_else() {
        let labels = Labels {
            status: StatusLabels::default(),
            characters: vec![
                CharacterLabel { name: "Ann".into(), face: Some(3), class: None },
                CharacterLabel { name: "Bob".into(), face: None, class: None },
            ],
            objects: vec![ObjectLabel {
                name: "Stone".into(),
                price: Some(9),
                help: vec!["Line one".into(), "two".into()],
                battle: true,
                ..ObjectLabel::default()
            }],
            growth: Vec::new(),
            units: Vec::new(),
            unit_faces: Vec::new(),
            launch_failed: String::new(),
        };
        let table = Translation::parse(
            "key\tzh\nstring:0\t甲\nobject:0\t石頭\nhelp:0\t第一行\\n第二行{FC}\n",
        )
        .unwrap();
        let shown = translated(&labels, &table);
        assert_eq!(shown.characters[0].name, "甲");
        assert_eq!(shown.characters[0].face, Some(3));
        assert_eq!(shown.characters[1].name, "Bob", "not translated: English stays");
        assert_eq!(shown.objects[0].name, "石頭");
        assert_eq!(shown.objects[0].help, ["第一行", "第二行Z"]);
        assert_eq!((shown.objects[0].price, shown.objects[0].battle), (Some(9), true));
    }

    #[test]
    fn the_failed_launch_cards_line_is_translated_whole_or_not_at_all() {
        let labels = Labels { launch_failed: "First. Second.".into(), ..Labels::default() };
        let line =
            |file: &str| translated(&labels, &Translation::parse(file).unwrap()).launch_failed;
        let both = "key\tzh\nstr7:0x01\t\u{7532}\\n\u{4e59}{auto}\nstr7:0x02\t\u{4e19}\n";
        assert_eq!(line(both), "\u{7532} \u{4e59} \u{4e19}");
        // One of the two alone would lose the other: the game's own words stay
        assert_eq!(line("key\tzh\nstr7:0x01\t\u{7532}\n"), "First. Second.");
        assert_eq!(line("key\tzh\nobject:9\t\u{7532}\n"), "First. Second.");
    }

    #[test]
    fn a_character_without_an_object_of_its_name_has_no_face() {
        let labels = Labels {
            status: StatusLabels::default(),
            characters: vec![CharacterLabel { name: "Krillin".into(), face: None, class: None }],
            objects: vec![ObjectLabel::default()],
            growth: Vec::new(),
            units: Vec::new(),
            unit_faces: Vec::new(),
            launch_failed: String::new(),
        };
        assert_eq!(labels.characters[0].face, None);
    }

    /// The cast slot 9 of a chapter, as its image gives it: unit 107, face 80, a cap of 3.
    fn trunks(class: Option<u8>) -> ssd_mod::ImageCast {
        let text = "[[chapter]]\nid = \"c\"\nname = \"x\"\nmap = 0\nleader = [1, 1]\nfollower = [1, 1]\n\
            party = [{ character = 9, level = 1 }]\n[[chapter.cast]]\nslot = 9\nname = \"Trunks\"\nface = 80\n\
            unit = 107\ncap = 3\n[chapter.cast.curve]\nhp = { a = 80, b = 10, c = 1 }\nki = { a = 4, b = 0, c = 1 }\n\
            bp = { a = 0, b = 100, c = 1 }\nexp = { a = -10, b = 10, c = 1 }\ntie = 7\n";
        let slot = ssd_mod::chapter::parse(text).unwrap().remove(0).cast.remove(0);
        ssd_mod::ImageCast { slot, class }
    }

    #[test]
    fn a_cast_with_a_cap_past_100_has_its_exp_up_to_it_for_the_status_screen() {
        let mut cast = trunks(None);
        cast.slot.cap = 999;
        let mut labels = twelve();
        apply_cast(&mut labels, &[cast], |_| None);
        // Entry `level` is the EXP the level after it begins at (CURVE: 10 L - 10, then the law from row 100).
        let levels = &labels.status.levels[9];
        assert_eq!((levels.len(), levels[99]), (999, 990));
        let row_100 = ssd_menus::levels::Anchor {
            level: 100,
            bp: 505_000,
            ki: 400,
            max_hp: 1_080,
            exp: 990,
            byte_0e: 7,
        };
        assert_eq!(u64::from(levels[100]), row_100.at(101).exp);
        assert_eq!(labels.growth[9].cap, 100, "the rows the editor has");
    }

    /// Twelve characters with a growth and EXP levels each, as the catalogue's labels have them.
    fn twelve() -> Labels {
        let character = CharacterLabel { name: "Tsumuri".to_owned(), face: None, class: Some(1) };
        Labels {
            characters: vec![character; 12],
            growth: vec![Growth::default(); 12],
            status: StatusLabels { levels: vec![Vec::new(); 12], ..StatusLabels::default() },
            ..Labels::default()
        }
    }

    #[test]
    fn a_cast_slot_takes_the_casts_name_face_class_and_levels_and_the_others_keep_theirs() {
        let mut labels = twelve();
        apply_cast(&mut labels, &[trunks(Some(4))], |_| Some(2));
        // In a battle a fighter is portrayed by his unit: the cast's unit by the slot's face
        let slot = trunks(Some(4)).slot;
        assert_eq!(labels.unit_faces, [(slot.unit, slot.face)]);
        let slot = &labels.characters[9];
        assert_eq!((slot.name.as_str(), slot.face, slot.class), ("Trunks", Some(80), Some(4)));
        assert_eq!(labels.characters[8], twelve().characters[8]);
        let growth = &labels.growth[9];
        assert_eq!((growth.cap, growth.min), (3, 1));
        assert_eq!((&growth.bp[..], &growth.max_ki[..]), (&[100, 300, 600][..], &[4, 8, 12][..]));
        assert_eq!(
            (&growth.max_hp[..], &growth.byte_0e[..]),
            (&[90, 100, 110][..], &[7, 7, 7][..])
        );
        assert_eq!(growth.exp, [0, 10, 20]);
        assert_eq!(labels.status.levels[9], [0, 10, 20]);
        assert_eq!(labels.status.levels[8], Vec::<u32>::new());
    }

    #[test]
    fn a_cast_unit_without_a_pack_row_has_the_class_of_the_original_unit() {
        let mut labels = twelve();
        apply_cast(&mut labels, &[trunks(None)], |unit| (unit == 107).then_some(2));
        assert_eq!(labels.characters[9].class, Some(2));
        let mut unchanged = twelve();
        apply_cast(&mut unchanged, &[], |_| Some(2));
        assert_eq!(unchanged, twelve(), "no cast, no change");
    }
}
