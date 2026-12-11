//! The pose variants of a pack (M10, batch 6b): `[[pose_variant]]`, a picture drawn in place of the art of a battle pose while a
//! condition of the game holds, or in every frame (`always`).
//!
//! ```toml
//! [[pose_variant]]                  # one per variant: the object's art it replaces, and when
//! art = "battle-goku-ssj-000"
//! when = "kaioken"                  # a condition the game has, by name (see [`Condition`])
//! file = "art/hd/variants/battle-goku-ssj-000.png"
//! margin = 24                       # art pixels on each side of the object's picture (a whole number of game pixels)
//! ```
//!
//! A variant is HD only: the Enhanced picture draws it (`ssd-hd`), over the box of the object's picture grown by the margin.
//! The pack holds no code. Its file is not needed by the checks: a variant whose file is missing is not drawn.
//!
//! An object may have one variant for each condition. When more than one holds, a specific condition (`kaioken`, `unit N`)
//! is drawn before `always` (see [`drawn`]).

use crate::manifest::PoseVariantEntry;

/// The conditions a variant can name. The Enhanced picture reads each one from the game's work RAM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Condition {
    /// The Kaioken of the Super Saiyan Goku is on: `$0C36` bit 7 is set, and a party record (`$0B00 + 0x20 * k`, for the
    /// nine records) has unit `$3B` at `+01` (`docs/re/data/kaioken-bp.md`, section 4).
    Kaioken,
    /// Every frame: the variant is drawn whenever the renderer draws its object, unless a variant of the same object for a
    /// specific condition holds.
    Always,
    /// `unit N`: the fighter that shows the pose is unit `N` (0 to [`MAX_UNIT`]), told by the pose's OBJ palette and the
    /// work RAM from before the frame ran (`docs/re/data/battle.md`, "Which fighter a palette shows").
    Unit(u8),
    /// `leader N`: the party's first fighter is character `N` (0 to [`MAX_LEADER`]). It is for the walking figure of the
    /// field, which a pack redraws as the one who leads.
    Leader(u8),
}

/// Where the forms the enemies have just left are noted in work RAM (`ssd_game::mods::unit_form` writes them, the
/// Enhanced picture reads them): [`LEFT_MARKER`], then for each of the five enemy slots the unit that stands in it and
/// the unit it was before its last change of form (`$FF $FF`: it has not changed). A slot's pose can still be the left
/// form's, drawn on screen until the new form's first pose is: the left form's variant draws a pose the new unit has
/// none for.
pub const LEFT_FORMS: u32 = 0x7F_FA00;
/// The marker of the notes: without it there are none.
pub const LEFT_MARKER: [u8; 4] = *b"SSDl";
/// The bytes of the notes.
pub const LEFT_LEN: usize = 4 + 2 * 5;

/// The notes the bytes at [`LEFT_FORMS`] hold, by enemy slot: (the unit now, the unit before).
#[must_use]
pub fn left_forms(bytes: &[u8]) -> [Option<(u8, u8)>; 5] {
    let marked = bytes.len() >= LEFT_LEN && bytes[..4] == LEFT_MARKER;
    std::array::from_fn(|slot| {
        let (unit, before) = (marked.then(|| bytes[4 + 2 * slot])?, bytes[5 + 2 * slot]);
        (unit <= MAX_UNIT && before <= MAX_UNIT).then_some((unit, before))
    })
}

/// The largest unit [`Condition::Unit`] can name (`$FF` is no unit).
pub const MAX_UNIT: u8 = 254;

/// The largest character [`Condition::Leader`] can name.
pub const MAX_LEADER: u8 = 11;

/// The names of the conditions that take no number, each with its condition.
const NAMES: &[(&str, Condition)] =
    &[("kaioken", Condition::Kaioken), ("always", Condition::Always)];

impl Condition {
    /// The condition a manifest names by `name`, or `None` for a name the game does not have. A unit's number is written
    /// in one way only (no sign, no leading zero): the checks for a second variant of one condition compare the names.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        if let Some(number) = name.strip_prefix("unit ") {
            let unit: u8 = number.parse().ok()?;
            return (unit <= MAX_UNIT && unit.to_string() == number).then_some(Self::Unit(unit));
        }
        if let Some(number) = name.strip_prefix("leader ") {
            let character: u8 = number.parse().ok()?;
            return (character <= MAX_LEADER && character.to_string() == number)
                .then_some(Self::Leader(character));
        }
        NAMES.iter().find(|(known, _)| *known == name).map(|&(_, condition)| condition)
    }

    /// Whether the condition is a state of the game, not [`Condition::Always`].
    #[must_use]
    pub fn is_specific(self) -> bool {
        self != Self::Always
    }
}

/// Of the conditions of one object's variants that hold, in the order of the variants, the position of the one drawn: the
/// first with a specific condition, else the first `always`. `None` when none holds.
#[must_use]
pub fn drawn(holding: impl IntoIterator<Item = Condition>) -> Option<usize> {
    let mut fallback = None;
    for (at, condition) in holding.into_iter().enumerate() {
        if condition.is_specific() {
            return Some(at);
        }
        fallback = fallback.or(Some(at));
    }
    fallback
}

/// The largest margin, in art pixels on each side of the object's picture (24 game pixels).
pub const MAX_MARGIN: u32 = 96;

/// Why a variant entry is refused, if it is: an empty `art` or `file`, a condition the game does not have (the message lists
/// the known ones), or a margin that is not a multiple of 4 (a whole game pixel) up to [`MAX_MARGIN`].
#[must_use]
pub fn refusal(entry: &PoseVariantEntry) -> Option<String> {
    if entry.art.is_empty() || entry.file.is_empty() {
        return Some("`art` and `file` must name the object and its picture".to_owned());
    }
    if Condition::from_name(&entry.when).is_none() {
        let names: Vec<&str> = NAMES.iter().map(|&(name, _)| name).collect();
        return Some(format!(
            "the condition `{}` is not known; the known conditions are: {}, unit N (N from 0 to {MAX_UNIT}), \
             leader N (N from 0 to {MAX_LEADER})",
            entry.when,
            names.join(", ")
        ));
    }
    if !entry.margin.is_multiple_of(4) || entry.margin > MAX_MARGIN {
        return Some(format!(
            "`margin` is {}; it must be a multiple of 4 up to {MAX_MARGIN} (whole game pixels)",
            entry.margin
        ));
    }
    None
}

/// The keys of a `[[pose_stand_in]]` entry (the pose, the one drawn and that one mirrored); `None` when one of them
/// is not 16 hexadecimal digits.
#[must_use]
pub fn stand_in_keys(entry: &crate::PoseStandInEntry) -> Option<[u64; 3]> {
    let key = |text: &str| {
        (text.len() == 16 && text.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| u64::from_str_radix(text, 16).ok())
            .flatten()
    };
    Some([key(&entry.key)?, key(&entry.draw)?, key(&entry.as_mirrored)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(when: &str, margin: u32) -> PoseVariantEntry {
        PoseVariantEntry {
            art: "battle-goku-ssj-000".to_owned(),
            when: when.to_owned(),
            file: "art/hd/variants/battle-goku-ssj-000.png".to_owned(),
            margin,
            chapters: Vec::new(),
        }
    }

    #[test]
    fn a_known_condition_is_read_by_its_name_and_another_is_refused_with_the_known_ones() {
        assert_eq!(Condition::from_name("kaioken"), Some(Condition::Kaioken));
        assert_eq!(Condition::from_name("Kaioken"), None, "the names are lower case");
        assert_eq!(refusal(&entry("kaioken", 24)), None);
        let refused = refusal(&entry("bloom", 24)).unwrap();
        assert!(
            refused.contains("`bloom`")
                && refused.contains("kaioken")
                && refused.contains("always"),
            "{refused}"
        );
    }

    #[test]
    fn unit_condition_parses() {
        assert_eq!(Condition::from_name("unit 107"), Some(Condition::Unit(107)));
        assert_eq!(Condition::from_name("unit 0"), Some(Condition::Unit(0)));
        assert_eq!(Condition::from_name("unit 254"), Some(Condition::Unit(254)));
        // One name for each unit, so that two entries for one unit are seen as the same condition
        for bad in
            ["unit 255", "unit 300", "unit", "unit ", "unit 007", "unit +7", "unit -1", "Unit 7"]
        {
            assert_eq!(Condition::from_name(bad), None, "{bad}");
        }
        assert!(Condition::Unit(107).is_specific());
        assert_eq!(refusal(&entry("unit 107", 24)), None);
        let refused = refusal(&entry("unit 300", 24)).unwrap();
        assert!(refused.contains("`unit 300`") && refused.contains("unit N"), "{refused}");
        assert_eq!(drawn([Condition::Always, Condition::Unit(107)]), Some(1));
    }

    #[test]
    fn always_is_a_condition_with_the_rules_of_the_others() {
        assert_eq!(Condition::from_name("always"), Some(Condition::Always));
        assert_eq!(Condition::from_name("Always"), None, "the names are lower case");
        assert!(!Condition::Always.is_specific() && Condition::Kaioken.is_specific());
        assert_eq!(refusal(&entry("always", 24)), None);
        assert!(refusal(&entry("always", 23)).is_some(), "the margin's rule");
        assert!(refusal(&entry("always", MAX_MARGIN + 4)).is_some());
    }

    #[test]
    fn a_specific_condition_is_drawn_before_always_and_always_otherwise() {
        use Condition::{Always, Kaioken};
        assert_eq!(drawn([]), None, "nothing holds");
        assert_eq!(drawn([Always]), Some(0), "always alone");
        assert_eq!(drawn([Kaioken]), Some(0));
        assert_eq!(drawn([Always, Kaioken]), Some(1), "the Kaioken wins while it holds");
        assert_eq!(drawn([Kaioken, Always]), Some(0), "whatever the order of the variants");
        assert_eq!(drawn([Always, Always]), Some(0), "the first of two of the same kind");
    }

    #[test]
    fn a_margin_is_a_whole_number_of_game_pixels_up_to_the_limit() {
        assert_eq!(refusal(&entry("kaioken", 0)), None, "no margin is allowed");
        assert_eq!(refusal(&entry("kaioken", MAX_MARGIN)), None);
        assert!(refusal(&entry("kaioken", 23)).is_some(), "not a whole game pixel");
        assert!(refusal(&entry("kaioken", MAX_MARGIN + 4)).is_some(), "past the limit");
    }

    #[test]
    fn an_entry_without_its_art_or_its_file_is_refused() {
        let mut no_art = entry("kaioken", 24);
        no_art.art.clear();
        assert!(refusal(&no_art).is_some());
        let mut no_file = entry("kaioken", 24);
        no_file.file.clear();
        assert!(refusal(&no_file).is_some());
    }

    #[test]
    fn a_stand_in_gives_its_three_keys_of_sixteen_digits_or_none() {
        let entry = |key: &str| crate::PoseStandInEntry {
            key: key.to_owned(),
            draw: "00000000000000ff".to_owned(),
            as_mirrored: "ff00000000000000".to_owned(),
            when: None,
            chapters: Vec::new(),
        };
        let keys = super::stand_in_keys(&entry("0123456789abcdef"));
        assert_eq!(keys, Some([0x0123_4567_89ab_cdef, 0xff, 0xff00_0000_0000_0000]));
        for bad in ["", "123", "0123456789abcdeg", "+123456789abcdef"] {
            assert_eq!(super::stand_in_keys(&entry(bad)), None, "{bad:?}");
        }
    }

    #[test]
    fn leader_names_the_character_who_walks() {
        assert_eq!(Condition::from_name("leader 7"), Some(Condition::Leader(7)));
        assert_eq!(Condition::from_name("leader 11"), Some(Condition::Leader(11)));
        for bad in ["leader 12", "leader 07", "leader", "leader -1"] {
            assert_eq!(Condition::from_name(bad), None, "{bad}");
        }
        assert!(Condition::Leader(7).is_specific());
        assert_eq!(refusal(&entry("leader 7", 0)), None);
    }
}
