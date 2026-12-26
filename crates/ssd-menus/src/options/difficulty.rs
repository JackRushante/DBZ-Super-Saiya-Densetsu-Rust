//! The Difficulty page (saved with the game): the preset, what it sets, and the way to the Cheats screen.
//!
//! A preset is three cheat values written together: the enemy power and the EXP of the Cheats screen, and the money
//! multiplier (the zeni the story's events give). Normal is all three at x1, the original game. The preset is read off
//! the cheats, never stored apart: when one of the three is changed on the Cheats screen it reads Custom, and the
//! last change wins. Easy and Hard are cheats like any other, so the save they are made on carries the CHEATS badge.

use super::{Kind, Opens, RowDef, Source, Values, View};
use crate::cheats::{Cheats, MONEY_NEUTRAL, Setting};

/// The presets, in the order of the row.
pub const PRESETS: &[&str] = &["Easy", "Normal", "Hard"];
/// The place of Normal among [`PRESETS`].
pub const NORMAL: usize = 1;

/// The key the money step is kept under in the slot file.
pub const MONEY_KEY: &str = "difficulty.money";
/// The key the preset is written under in the slot file when a save is made (informational: it is read off the cheats).
pub const PRESET_KEY: &str = "difficulty.preset";

/// The key the cheat "Always drop" is kept under in the slot file: beside the money and for the same reason, the layout
/// of the saved cheats stays the one an older version reads.
pub const ALWAYS_DROP_KEY: &str = "cheats.always_drop";

/// What a preset sets: the step of the enemy power, of the EXP, and of the money, in their lists.
/// Easy: power x1/2, EXP x2, money x2. Normal: all x1. Hard: power x2, EXP x1, money x1/2.
const SETS: [(usize, usize, usize); 3] = [(0, 1, 2), (1, 0, MONEY_NEUTRAL), (2, 0, 0)];

/// Writes preset `index` (Easy, Normal or Hard) into `cheats`: the three values it sets, nothing else.
pub fn apply(cheats: &mut Cheats, index: usize) {
    let (power, exp, money) = SETS[index.min(SETS.len() - 1)];
    cheats.set_index(Setting::Power, power);
    cheats.set_index(Setting::Exp, exp);
    cheats.set_money_index(money);
}

/// The preset the cheats are on: none (Custom) when the three values are not those of one of the presets.
#[must_use]
pub fn preset_of(cheats: &Cheats) -> Option<usize> {
    let now = (cheats.index(Setting::Power), cheats.index(Setting::Exp), cheats.money_index());
    SETS.iter().position(|&set| set == now)
}

/// Copies the run's difficulty into the slot's values for a save: the money step, the preset and the cheat "Always drop"
/// (a value that is the default is left out, so the file only holds what differs).
pub fn store(cheats: &Cheats, values: &mut Values) {
    if cheats.money_on() {
        values.set(MONEY_KEY, cheats.money_index() as i64);
    } else {
        values.remove(MONEY_KEY);
    }
    if cheats.always_drop() {
        values.set(ALWAYS_DROP_KEY, 1);
    } else {
        values.remove(ALWAYS_DROP_KEY);
    }
    match preset_of(cheats) {
        Some(NORMAL) => values.remove(PRESET_KEY),
        // Custom is written as the number after the last preset.
        other => values.set(PRESET_KEY, other.unwrap_or(PRESETS.len()) as i64),
    }
}

/// Puts the slot's saved money step and "Always drop" into `cheats` (the other values come with the cheats).
pub fn restore(values: &Values, cheats: &mut Cheats) {
    let index = values
        .get(MONEY_KEY)
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or(MONEY_NEUTRAL);
    cheats.set_money_index(index);
    cheats.set_always_drop(values.get(ALWAYS_DROP_KEY) == Some(1));
}

/// The key of the Enemy levels row (stored: 0 follows the party, 1 is the original's).
pub const ENEMY_LEVELS_KEY: &str = "difficulty.enemy_levels";

static ENEMY_LEVELS_OFFERED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Shows (or hides) the Enemy levels row: the app turns it on for a run of the main story whose data packs make the
/// enemies follow the party (`enemy_scaling`). A chapter keeps its own rules, and a run without the feature has
/// nothing to turn off.
pub fn offer_enemy_levels(on: bool) {
    ENEMY_LEVELS_OFFERED.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Whether the Enemy levels row is offered in this run.
#[must_use]
pub fn enemy_levels_offered() -> bool {
    ENEMY_LEVELS_OFFERED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether the slot's `values` ask for the original's own enemies (nothing stored: they follow the party).
#[must_use]
pub fn original_enemies(values: &Values) -> bool {
    values.get(ENEMY_LEVELS_KEY) == Some(1)
}

/// The key of the Zeni from battles row (stored: 0 off, as the original; 1 on).
pub const BATTLE_ZENI_KEY: &str = "difficulty.battle_zeni";

/// Whether the slot's `values` ask for zeni from the random battles.
#[must_use]
pub fn battle_zeni(values: &Values) -> bool {
    values.get(BATTLE_ZENI_KEY) == Some(1)
}

/// The key of the Quick win row (stored: 0 off, as the original; 1 on).
pub const QUICK_WIN_KEY: &str = "difficulty.quick_win";

/// Whether the slot's `values` ask for the random battles against weak enemies to be won at once.
#[must_use]
pub fn quick_win(values: &Values) -> bool {
    values.get(QUICK_WIN_KEY) == Some(1)
}

const OFF_ON: &[&str] = &["Off", "On"];
const POWER: &[&str] = &["×½", "×1", "×2", "×3", "×5"];
const EXP: &[&str] = &["×1", "×2", "×3", "×5", "×10"];
const MONEY: &[&str] = &["×½", "×1", "×2"];

/// The text of the info row `key`, given the values of the page's rows (as the screen shows them).
#[must_use]
pub fn info_text(key: &str, shown: &[usize]) -> String {
    let labels = match key {
        "difficulty.power" => POWER,
        "difficulty.exp" => EXP,
        MONEY_KEY => MONEY,
        _ => return String::new(),
    };
    let at = ROWS.iter().position(|row| row.key == key).unwrap_or(0);
    labels.get(shown.get(at).copied().unwrap_or(0)).copied().unwrap_or("?").to_owned()
}

/// The small caption left of the value of the info row `key`.
#[must_use]
pub fn info_caption(key: &str) -> &'static str {
    match key {
        "difficulty.power" => "Cheats: Enemy power",
        "difficulty.exp" => "Cheats: EXP",
        MONEY_KEY => "Zeni multiplier",
        _ => "",
    }
}

/// The rows every run has, and then `$extra`.
macro_rules! rows {
    ($($extra:expr),*) => {
        &[
            RowDef {
                key: PRESET_KEY,
                label: "Difficulty",
                group: "Preset",
                help: "Sets enemy power, EXP and money together. Normal is the original game. Easy and Hard mark the save with the CHEATS badge.",
                kind: Kind::Choice(PRESETS),
                source: Source::Preset,
            },
            RowDef {
                key: "difficulty.note_badge",
                label: "",
                group: "Preset",
                help: "",
                kind: Kind::Note(
                    "Easy and Hard mark the save with the CHEATS badge. Only Normal is clean.",
                ),
                source: Source::None,
            },
            RowDef {
                key: "difficulty.power",
                label: "Enemy power",
                group: "The preset sets",
                help: "",
                kind: Kind::Info,
                source: Source::View(View::Power),
            },
            RowDef {
                key: "difficulty.exp",
                label: "EXP per battle",
                group: "The preset sets",
                help: "",
                kind: Kind::Info,
                source: Source::View(View::Exp),
            },
            RowDef {
                key: MONEY_KEY,
                label: "Money from events",
                group: "The preset sets",
                help: "",
                kind: Kind::Info,
                source: Source::View(View::Money),
            },
            RowDef {
                key: "difficulty.cheats",
                label: "Cheats screen",
                group: "Fine control",
                help: "Damage, defence, encounters, Z cards and more, step by step. A preset changed there reads Custom.",
                kind: Kind::Button("Open Cheats"),
                source: Source::Opens(Opens::Cheats),
            },
            RowDef {
                key: BATTLE_ZENI_KEY,
                label: "Zeni from battles",
                group: "Fine control",
                help: "A won random battle also pays Zeni, more for more enemies. Packs that pay keep their own amounts.",
                kind: Kind::Choice(OFF_ON),
                source: Source::Stored { default: 0 },
            },
            RowDef {
                key: QUICK_WIN_KEY,
                label: "Quick win",
                group: "Fine control",
                help: "A random battle against less than half your party's BP is won at once, with its EXP and items.",
                kind: Kind::Choice(OFF_ON),
                source: Source::Stored { default: 0 },
            },
            $($extra,)*
        ]
    };
}

/// The rows of the page.
pub const ROWS: &[RowDef] = rows!();

/// The rows of a run whose packs make the enemies follow the party ([`offer_enemy_levels`]).
pub const ROWS_WITH_ENEMIES: &[RowDef] = rows!(RowDef {
    key: ENEMY_LEVELS_KEY,
    label: "Enemy levels",
    group: super::PACKS_GROUP,
    help: "Follow the party: the pack's enemies grow with your levels. Original: the game's own level, HP, BP and EXP. Applies from the next battle.",
    kind: Kind::Choice(&["Follow the party", "Original"]),
    source: Source::Stored { default: 0 },
});

/// A line under the rows, if the page has one.
pub const NOTE: Option<&str> =
    Some("The preset and the Cheats screen write the same numbers: the last change wins.");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cheats::Multiplier;
    use crate::options::Effect;

    #[test]
    fn each_preset_sets_the_three_values_of_the_owners_table_and_is_read_back() {
        let mut cheats = Cheats::neutral();
        assert_eq!(preset_of(&cheats), Some(NORMAL), "the original is Normal");
        apply(&mut cheats, 0);
        assert_eq!(cheats.multiplier(Setting::Power), Multiplier::new(1, 2));
        assert_eq!(cheats.multiplier(Setting::Exp), Multiplier::new(2, 1));
        assert_eq!(cheats.money(), Multiplier::new(2, 1));
        assert_eq!(preset_of(&cheats), Some(0));
        apply(&mut cheats, 2);
        assert_eq!(cheats.multiplier(Setting::Power), Multiplier::new(2, 1));
        assert_eq!(cheats.multiplier(Setting::Exp), Multiplier::new(1, 1));
        assert_eq!(cheats.money(), Multiplier::new(1, 2));
        assert_eq!(preset_of(&cheats), Some(2));
        apply(&mut cheats, 1);
        assert!(cheats.is_neutral() && preset_of(&cheats) == Some(NORMAL));
    }

    #[test]
    fn the_presets_leave_the_other_cheats_alone_and_a_changed_value_reads_custom() {
        let mut cheats = Cheats::neutral();
        cheats.set_index(Setting::Damage, 4);
        cheats.set_zeni(true);
        apply(&mut cheats, 0);
        assert_eq!((cheats.index(Setting::Damage), cheats.zeni()), (4, true));
        cheats.set_index(Setting::Exp, 3);
        assert_eq!(preset_of(&cheats), None, "EXP changed on the Cheats screen: Custom");
        let mut other = Cheats::neutral();
        apply(&mut other, 2);
        other.set_money_index(2);
        assert_eq!(preset_of(&other), None, "money alone makes it Custom");
        assert!(!other.is_neutral());
    }

    #[test]
    fn the_preset_row_writes_the_cheats_and_custom_is_past_the_last_choice() {
        let row = &ROWS[0];
        let (mut values, mut cheats) = (Values::new(), Cheats::neutral());
        assert_eq!(row.index(&values, &cheats, 0), NORMAL);
        assert_eq!(row.step(&mut values, &mut cheats, 0, 1), Effect::Cheats);
        assert_eq!(row.index(&values, &cheats, 0), 2, "Hard");
        assert_eq!(cheats.money(), Multiplier::new(1, 2));
        cheats.set_index(Setting::Power, 3);
        assert_eq!(row.index(&values, &cheats, 0), PRESETS.len(), "Custom: no choice is chosen");
        assert_eq!(row.step(&mut values, &mut cheats, 0, 1), Effect::Cheats);
        assert_eq!(row.index(&values, &cheats, 0), 0, "Right from Custom wraps to Easy");
        assert_eq!(row.reset(&mut values, &mut cheats), Effect::Cheats);
        assert!(cheats.is_neutral(), "reset is Normal");
        assert!(values.is_empty(), "nothing is stored by the row: the cheats are the one truth");
    }

    #[test]
    fn the_info_rows_show_the_cheats_and_do_not_move() {
        let mut cheats = Cheats::neutral();
        apply(&mut cheats, 0);
        let values = Values::new();
        let indices: Vec<usize> = ROWS.iter().map(|row| row.index(&values, &cheats, 0)).collect();
        let shown: Vec<String> =
            ROWS[2..5].iter().map(|row| info_text(row.key, &indices)).collect();
        assert_eq!(shown, ["×½", "×2", "×2"], "Easy: power x1/2, EXP x2, money x2");
        assert_eq!(info_caption("difficulty.exp"), "Cheats: EXP");
        let mut values = Values::new();
        assert_eq!(ROWS[2].step(&mut values, &mut cheats, 0, 1), Effect::None);
        assert!(ROWS[2].is_info() && ROWS[1].is_info() && !ROWS[0].is_info());
    }

    #[test]
    fn the_enemy_levels_row_is_after_the_others_and_follows_the_party_until_it_is_changed() {
        assert_eq!(&ROWS_WITH_ENEMIES[..ROWS.len()], ROWS, "the places info_text reads stay");
        let row = &ROWS_WITH_ENEMIES[ROWS.len()];
        let (mut values, mut cheats) = (Values::new(), Cheats::neutral());
        assert_eq!(row.index(&values, &cheats, 0), 0, "an old save has no value: follow the party");
        assert!(!original_enemies(&values));
        assert_eq!(row.step(&mut values, &mut cheats, 0, 1), Effect::Stored);
        assert!(original_enemies(&values));
        assert!(cheats.is_neutral(), "not a cheat: no badge");
        assert_eq!(row.reset(&mut values, &mut cheats), Effect::Stored);
        assert!(values.is_empty());
    }

    #[test]
    fn the_rules_of_the_random_battles_are_off_until_they_are_changed_and_are_no_cheats() {
        let check = |key: &str, on: fn(&Values) -> bool| {
            let row = ROWS.iter().find(|row| row.key == key).expect("in every run");
            let (mut values, mut cheats) = (Values::new(), Cheats::neutral());
            assert_eq!(row.index(&values, &cheats, 0), 0, "{key}: an old save has no value");
            assert!(!on(&values));
            assert_eq!(row.step(&mut values, &mut cheats, 0, 1), Effect::Stored);
            assert!(on(&values), "{key}");
            assert!(cheats.is_neutral(), "no badge");
            // A Save writes the values with the difficulty's own, and leaves these alone.
            store(&cheats, &mut values);
            assert!(on(&values), "{key}");
            assert_eq!(row.reset(&mut values, &mut cheats), Effect::Stored);
            assert!(values.is_empty());
        };
        check(BATTLE_ZENI_KEY, battle_zeni);
        check(QUICK_WIN_KEY, quick_win);
    }

    #[test]
    fn the_slot_keeps_the_money_and_the_preset_for_a_save() {
        let mut cheats = Cheats::neutral();
        let mut values = Values::new();
        store(&cheats, &mut values);
        assert!(values.is_empty(), "Normal leaves the file clean");
        apply(&mut cheats, 2);
        store(&cheats, &mut values);
        assert_eq!((values.get(MONEY_KEY), values.get(PRESET_KEY)), (Some(0), Some(2)));
        let mut again = Cheats::neutral();
        restore(&values, &mut again);
        assert_eq!(again.money(), Multiplier::new(1, 2));
        cheats.set_index(Setting::Exp, 2);
        store(&cheats, &mut values);
        assert_eq!(values.get(PRESET_KEY), Some(3), "Custom");
        restore(&Values::new(), &mut again);
        assert!(!again.money_on());
    }

    #[test]
    fn the_slot_keeps_always_drop_beside_the_money_and_the_cheats_bytes_stay_those_of_an_older_version()
     {
        let mut cheats = Cheats::neutral();
        cheats.set_always_drop(true);
        assert_eq!(cheats.to_bytes(), Cheats::neutral().to_bytes(), "an older version reads them");
        let mut values = Values::new();
        store(&cheats, &mut values);
        assert_eq!(values.get(ALWAYS_DROP_KEY), Some(1));
        assert_eq!(values.get(PRESET_KEY), None, "it is no part of a preset");
        let mut again = Cheats::neutral();
        restore(&values, &mut again);
        assert!(again.always_drop() && !again.is_neutral());
        store(&Cheats::neutral(), &mut values);
        assert!(values.is_empty(), "off leaves the file as it was");
        restore(&values, &mut again);
        assert!(!again.always_drop());
    }
}
