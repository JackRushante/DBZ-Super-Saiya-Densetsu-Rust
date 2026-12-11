//! The price of a form's card in the story pack (`examples/story-trunks`): the list shows the card attack's own KI cost,
//! so it is the KI the turn takes (the form's, or the Super Saiyan card's), in every chapter.

use std::path::Path;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");

fn number(row: &toml::Table, key: &str) -> i64 {
    row.get(key).and_then(toml::Value::as_integer).unwrap_or(0)
}

fn rows(file: &str, table: &str) -> Vec<toml::Table> {
    let text = std::fs::read_to_string(Path::new(DIR).join(file)).unwrap();
    let all: toml::Table = text.parse().unwrap();
    let list = all.get(table).and_then(toml::Value::as_array).cloned().unwrap_or_default();
    list.into_iter().filter_map(|row| row.as_table().cloned()).collect()
}

/// Whether an entry of the manifest is for `chapter`.
fn is_for(row: &toml::Table, chapter: &str) -> bool {
    row.get("chapters")
        .and_then(toml::Value::as_array)
        .is_none_or(|list| list.iter().any(|c| c.as_str() == Some(chapter)))
}

#[test]
fn a_form_card_shows_the_ki_its_turn_takes() {
    let mut wrong = Vec::new();
    let mut cards = 0;
    for chapter in ["trunks", "androids", "cell"] {
        let files: Vec<String> = rows("pack.toml", "tables")
            .iter()
            .filter(|entry| is_for(entry, chapter))
            .map(|entry| entry["file"].as_str().unwrap().to_owned())
            .collect();
        let attacks: Vec<toml::Table> = files.iter().flat_map(|f| rows(f, "attack")).collect();
        let forms = files.iter().flat_map(|f| rows(f, "form"));
        let features = rows("pack.toml", "feature")
            .into_iter()
            .filter(|f| f["name"].as_str() == Some("super_saiyan_card") && is_for(f, chapter));
        for card in forms.chain(features) {
            cards += 1;
            let id = number(&card, "attack");
            let attack = attacks
                .iter()
                .find(|a| number(a, "id") == id)
                .unwrap_or_else(|| panic!("{chapter}: attack {id}"));
            if number(attack, "ki") != number(&card, "ki_cost") {
                wrong.push(format!(
                    "{chapter}: attack {id} shows {} and takes {}",
                    number(attack, "ki"),
                    number(&card, "ki_cost")
                ));
            }
        }
    }
    assert!(cards >= 8, "the cards of the three chapters: {cards}");
    assert!(wrong.is_empty(), "{wrong:#?}");
}
