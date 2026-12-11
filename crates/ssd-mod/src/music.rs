//! Themed music (`docs/mods/music.md`). A theme is a name for a kind of moment (a recap, a boss fight). Two kinds of data
//! use it:
//!
//! - a **music pack** declares the recorded track of a theme (`[[track]]` in `pack.toml`, with an optional `[music]` table
//!   for how the tracks are played). The tracks are host data: they are not in the image the game runs on and a pack that
//!   only carries tracks does not change the set id, so turning it on or off keeps the saves and the save states.
//! - a **chapter pack** says when each theme plays (a `[[themes]]` file in `pack.toml`) and which song of the original game
//!   stands for it when no music pack has its track. This file is compiled into one item of the image
//!   (`Family::Triggers`, slot [`SLOT`]), which the game reads (`ssd_game::mods::music`).
//!
//! ```toml
//! [fallback]                  # the original's song of each theme, 1 to 13; a theme without one keeps the game's own song
//! boss = 9
//! cell = "menace"             # or another theme's name: it stands in (its track, else its song), one step only
//!
//! [[map]]                     # walking on these pack maps (64 to 127) plays the theme
//! maps = [65, 71]
//! theme = "field"
//!
//! [[scene]]                   # these pack scenes (82 to 255) play the theme
//! scenes = [82]
//! theme = "recap"             # or "off": the game's own music, over the map's theme
//!
//! [[battle]]                  # the battles of these encounter groups of the pack (112 to 255)
//! groups = [112]
//! theme = "boss"              # every other battle of a pack group or on a pack map plays "battle"
//! ```
//!
//! The data item: [`FIRST_THEMES`] bytes of fallbacks in the order of the names (0: none; 1 to 13: a song; [`STAND_IN`]
//! with a theme's code: that theme stands in), then three lists, each a count byte and that many pairs `key, theme`: the
//! maps, the scenes and the groups, each sorted by key. The fallbacks of the later themes are the same bytes in an item of
//! their own, slot [`MORE_SLOT`], which a set that gives none does not have: its images are as they were before them.

use crate::{Manifest, Pack, PackError};
use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};
use std::collections::BTreeMap;
use std::fmt;

/// The slot of `Family::Triggers` that holds the cues.
pub const SLOT: u16 = 6;
/// The slot of the fallbacks of the themes past the first [`FIRST_THEMES`].
pub const MORE_SLOT: u16 = 8;
/// The themes whose fallbacks are in the item of the cues; the later ones' are in [`MORE_SLOT`].
pub const FIRST_THEMES: usize = 11;
/// The bit of a fallback byte that names a theme standing in (its code is in the other bits), not a song.
pub const STAND_IN: u8 = 0x80;
/// The themes, in the order of their codes: the code of `THEMES[i]` is `i + 1`.
pub const THEMES: [&str; 15] = [
    "recap",
    "story",
    "field",
    "battle",
    "boss",
    "tension",
    "sad",
    "victory",
    "menace",
    "hype",
    "title",
    "cell",
    "room",
    "games",
    "awakening",
];
/// The code of no theme.
pub const NONE: u8 = 0;
/// The code of a cue that asks for the game's own music (`off`).
pub const OFF: u8 = 0xFF;
/// The code of the theme `battle`, the one of a battle no cue names.
pub const BATTLE: u8 = 4;
/// The code of the theme `title`: the title screen's, which only a music pack's track gives (no cue, no command and no
/// fallback names it).
pub const TITLE: u8 = 11;
/// The original's songs a theme may fall back on.
pub const SONGS: std::ops::RangeInclusive<i64> = 1..=13;
/// The first pack map, pack scene and pack group: the cues name nothing of the original, so the main story never changes.
pub const FIRST_PACK_MAP: i64 = 64;
pub const FIRST_PACK_SCENE: i64 = 82;
pub const FIRST_PACK_GROUP: i64 = 112;

/// The code of the theme `name`.
#[must_use]
pub fn code(name: &str) -> Option<u8> {
    THEMES.iter().position(|theme| *theme == name).map(|i| i as u8 + 1)
}

/// The name of the theme with code `code`.
#[must_use]
pub fn name(code: u8) -> Option<&'static str> {
    code.checked_sub(1).and_then(|i| THEMES.get(usize::from(i))).copied()
}

/// The cues of a set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cues {
    /// The fallback of each theme: a song, [`STAND_IN`] with a theme's code, or 0 for none.
    pub fallback: [u8; THEMES.len()],
    /// Map id to theme code.
    pub maps: BTreeMap<u8, u8>,
    /// Scene id to theme code or [`OFF`].
    pub scenes: BTreeMap<u8, u8>,
    /// Encounter group to theme code.
    pub groups: BTreeMap<u8, u8>,
}

impl Cues {
    /// Whether the cues say nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Adds the cues of `other`.
    ///
    /// # Errors
    ///
    /// A map, scene, group or fallback both name differently.
    pub fn merge(&mut self, other: &Self) -> Result<(), String> {
        for (theme, (mine, theirs)) in self.fallback.iter_mut().zip(other.fallback).enumerate() {
            if theirs != 0 {
                if *mine != 0 && *mine != theirs {
                    return Err(format!("two fallback songs for the theme `{}`", THEMES[theme]));
                }
                *mine = theirs;
            }
        }
        for (what, mine, theirs) in [
            ("map", &mut self.maps, &other.maps),
            ("scene", &mut self.scenes, &other.scenes),
            ("group", &mut self.groups, &other.groups),
        ] {
            for (&key, &theme) in theirs {
                if mine.insert(key, theme).is_some_and(|before| before != theme) {
                    return Err(format!("two themes for {what} {key}"));
                }
            }
        }
        Ok(())
    }

    /// A stand-in is one step: the theme it names does not itself stand on another.
    ///
    /// # Errors
    ///
    /// A theme that stands on one that stands on a theme (or on itself).
    pub fn stand_ins(&self) -> Result<(), String> {
        for (theme, &byte) in THEMES.iter().zip(&self.fallback) {
            if byte & STAND_IN == 0 {
                continue;
            }
            let named = usize::from(byte & !STAND_IN) - 1;
            if self.fallback[named] & STAND_IN != 0 {
                return Err(format!(
                    "fallback {theme}: `{}` stands in for another theme itself (one step only)",
                    THEMES[named]
                ));
            }
        }
        Ok(())
    }

    /// The item of the later themes' fallbacks ([`MORE_SLOT`]); `None` when they have none.
    #[must_use]
    pub fn encode_more(&self) -> Option<Vec<u8>> {
        let more = &self.fallback[FIRST_THEMES..];
        more.iter().any(|&byte| byte != 0).then(|| more.to_vec())
    }

    /// The data item (see the module documentation).
    ///
    /// # Errors
    ///
    /// A list longer than its count byte holds.
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let mut bytes = self.fallback[..FIRST_THEMES].to_vec();
        for (what, list) in
            [("maps", &self.maps), ("scenes", &self.scenes), ("groups", &self.groups)]
        {
            bytes.push(u8::try_from(list.len()).map_err(|_| format!("more than 255 {what}"))?);
            for (&key, &theme) in list {
                bytes.extend([key, theme]);
            }
        }
        Ok(bytes)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCues {
    #[serde(default)]
    fallback: BTreeMap<String, RawFallback>,
    #[serde(default)]
    map: Vec<RawMap>,
    #[serde(default)]
    scene: Vec<RawScene>,
    #[serde(default)]
    battle: Vec<RawBattle>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawFallback {
    Song(i64),
    Theme(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMap {
    maps: Vec<i64>,
    theme: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawScene {
    scenes: Vec<i64>,
    theme: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBattle {
    groups: Vec<i64>,
    theme: String,
}

fn theme_of(what: &str, word: &str, off: bool) -> Result<u8, String> {
    if off && word == "off" {
        return Ok(OFF);
    }
    if code(word) == Some(TITLE) {
        return Err(format!("{what}: the theme `title` is the title screen's, a track alone"));
    }
    code(word)
        .ok_or_else(|| format!("{what}: no theme `{word}` (the themes: {})", THEMES.join(", ")))
}

fn keys(
    what: &str,
    into: &mut BTreeMap<u8, u8>,
    keys: &[i64],
    first: i64,
    last: i64,
    theme: u8,
) -> Result<(), String> {
    for &key in keys {
        let key = u8::try_from(key)
            .ok()
            .filter(|_| (first..=last).contains(&key))
            .ok_or_else(|| format!("{what} {key} is not {first} to {last}"))?;
        if into.insert(key, theme).is_some() {
            return Err(format!("{what} {key} is named twice"));
        }
    }
    Ok(())
}

/// The cues of a `[[themes]]` file.
///
/// # Errors
///
/// A text that names what is wrong: not TOML, an unknown key or theme, a number out of range or named twice.
pub fn parse(text: &str) -> Result<Cues, String> {
    let raw: RawCues = toml::from_str(text).map_err(|error| error.to_string())?;
    let mut cues = Cues::default();
    for (word, fallback) in &raw.fallback {
        let theme = theme_of("fallback", word, false)?;
        let byte = match fallback {
            RawFallback::Song(song) => u8::try_from(*song)
                .ok()
                .filter(|_| SONGS.contains(song))
                .ok_or_else(|| format!("fallback {word}: song {song} is not 1 to 13"))?,
            RawFallback::Theme(named) => STAND_IN | theme_of("fallback", named, false)?,
        };
        cues.fallback[usize::from(theme - 1)] = byte;
    }
    cues.stand_ins()?;
    for entry in &raw.map {
        let theme = theme_of("[[map]]", &entry.theme, false)?;
        keys("map", &mut cues.maps, &entry.maps, FIRST_PACK_MAP, 127, theme)?;
    }
    for entry in &raw.scene {
        let theme = theme_of("[[scene]]", &entry.theme, true)?;
        keys("scene", &mut cues.scenes, &entry.scenes, FIRST_PACK_SCENE, 255, theme)?;
    }
    for entry in &raw.battle {
        let theme = theme_of("[[battle]]", &entry.theme, false)?;
        keys("group", &mut cues.groups, &entry.groups, FIRST_PACK_GROUP, 255, theme)?;
    }
    Ok(cues)
}

/// A time in a track, kept in milliseconds; written in the manifest in seconds (`12` or `12.5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Seconds(pub u32);

impl<'de> Deserialize<'de> for Seconds {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Time;
        impl Visitor<'_> for Time {
            type Value = Seconds;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a time in seconds, 0 to 3600")
            }
            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Seconds, E> {
                self.visit_f64(value as f64)
            }
            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Seconds, E> {
                self.visit_f64(value as f64)
            }
            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Seconds, E> {
                if (0.0..=3600.0).contains(&value) {
                    Ok(Seconds((value * 1000.0).round() as u32))
                } else {
                    Err(E::custom(format!("{value} is not a time of 0 to 3600 seconds")))
                }
            }
        }
        deserializer.deserialize_any(Time)
    }
}

impl Serialize for Seconds {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_f64(f64::from(self.0) / 1000.0)
    }
}

/// A `[[track]]` entry: the Ogg Vorbis file of a theme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrackEntry {
    /// The theme's name ([`THEMES`]).
    pub theme: String,
    /// The `.ogg` file, relative to the pack.
    pub file: String,
    /// Where the loop goes back to (the start of the track without one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_start: Option<Seconds>,
    /// Where the loop ends (the end of the track without one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_end: Option<Seconds>,
    /// The track's volume in percent, 0 to 200 (100 without one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<u8>,
}

/// The `[music]` table of a music pack: a sound of fewer bits and a lower rate, applied as the tracks are played.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MusicSettings {
    /// The bits of a sample, 4 to 16.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bits: Option<u8>,
    /// The samples per second, 4000 to 48000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate: Option<u32>,
}

/// A `[[themes]]` entry: the file of cues (see the module documentation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemesEntry {
    /// The file, relative to the pack.
    pub file: String,
    /// The chapters the entry is limited to (see [`crate::applies`]); empty: every session.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chapters: Vec<String>,
}

/// Whether the manifest carries tracks and nothing else: such a pack is host data and changes nothing of the game.
#[must_use]
pub fn only_tracks(manifest: &Manifest) -> bool {
    let rest = Manifest {
        pack: manifest.pack.clone(),
        depends: manifest.depends.clone(),
        track: manifest.track.clone(),
        music: manifest.music,
        data: Vec::new(),
        scene: Vec::new(),
        messages: Vec::new(),
        map: Vec::new(),
        triggers: Vec::new(),
        map_art: Vec::new(),
        face: Vec::new(),
        tables: Vec::new(),
        chapters: Vec::new(),
        feature: Vec::new(),
        pose_variant: Vec::new(),
        pose_stand_in: Vec::new(),
        map_prop: Vec::new(),
        still: Vec::new(),
        battle_background: Vec::new(),
        field_set: Vec::new(),
        themes: Vec::new(),
    };
    !manifest.track.is_empty() && rest == *manifest
}

/// The refusals of the music of a set: each track names a theme no other track of the set does, its file is an `.ogg`
/// the pack holds, its loop and volume are in range; the `[music]` table is in range; and each `[[themes]]` file is there.
pub(crate) fn check(packs: &[Pack]) -> Vec<PackError> {
    let mut errors = Vec::new();
    let mut given: BTreeMap<u8, &str> = BTreeMap::new();
    for pack in packs {
        let id = pack.manifest.pack.id.as_str();
        let mut refused = |detail: String| {
            errors.push(PackError::Track { pack: id.to_owned(), detail });
        };
        if let Some(settings) = pack.manifest.music {
            if settings.bits.is_some_and(|bits| !(4..=16).contains(&bits)) {
                refused("`bits` is 4 to 16".into());
            }
            if settings.rate.is_some_and(|rate| !(4000..=48_000).contains(&rate)) {
                refused("`rate` is 4000 to 48000".into());
            }
        }
        for track in &pack.manifest.track {
            let theme = &track.theme;
            match code(theme) {
                None => refused(format!("no theme `{theme}` (the themes: {})", THEMES.join(", "))),
                Some(theme_code) => {
                    if let Some(first) = given.insert(theme_code, id) {
                        refused(format!(
                            "the pack `{first}` has a track for the theme `{theme}` already"
                        ));
                    }
                }
            }
            if std::path::Path::new(&track.file).extension().is_none_or(|ext| ext != "ogg") {
                refused(format!("{}: a track is an Ogg Vorbis file, `.ogg`", track.file));
            }
            match pack.picture_head(&track.file) {
                None => refused(format!("{}: the pack does not hold the file", track.file)),
                Some(head) if !head.starts_with(b"OggS") => {
                    refused(format!("{}: not an Ogg file", track.file));
                }
                Some(_) => {}
            }
            let start = track.loop_start.unwrap_or(Seconds(0));
            if track.loop_end.is_some_and(|end| end <= start) {
                refused(format!("{}: `loop_end` is not after `loop_start`", track.file));
            }
            if track.volume.is_some_and(|volume| volume > 200) {
                refused(format!("{}: `volume` is 0 to 200", track.file));
            }
        }
        for entry in &pack.manifest.themes {
            if !pack.files.contains_key(&entry.file) {
                errors
                    .push(PackError::MissingFile { pack: id.to_owned(), file: entry.file.clone() });
            }
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUES: &str = r#"
[fallback]
boss = 9
recap = 2
[[map]]
maps = [65, 71]
theme = "field"
[[scene]]
scenes = [90]
theme = "tension"
[[scene]]
scenes = [91]
theme = "off"
[[battle]]
groups = [120, 112]
theme = "boss"
"#;

    #[test]
    fn themes_have_codes_from_one() {
        assert_eq!(code("recap"), Some(1));
        assert_eq!(code("battle"), Some(BATTLE));
        assert_eq!(name(5), Some("boss"));
        assert_eq!((code("menace"), code("hype"), code("title")), (Some(9), Some(10), Some(TITLE)));
        assert_eq!(
            (code("cell"), code("room"), code("games"), code("awakening")),
            (Some(12), Some(13), Some(14), Some(15))
        );
        assert_eq!(name(16), None);
        assert_eq!((code("nope"), name(NONE), name(OFF)), (None, None, None));
    }

    #[test]
    fn a_cue_file_parses_and_encodes_sorted() {
        let cues = parse(CUES).unwrap();
        assert_eq!(cues.fallback, [2, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            cues.encode().unwrap(),
            [
                2, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 2, 65, 3, 71, 3, 2, 90, 6, 91, OFF, 2, 112, 5,
                120, 5
            ]
        );
    }

    #[test]
    fn a_cue_of_the_original_game_or_a_wrong_word_is_refused() {
        for (text, wanted) in [
            ("[[map]]\nmaps = [5]\ntheme = \"field\"", "map 5"),
            ("[[scene]]\nscenes = [3]\ntheme = \"sad\"", "scene 3"),
            ("[[battle]]\ngroups = [10]\ntheme = \"boss\"", "group 10"),
            ("[[map]]\nmaps = [65]\ntheme = \"off\"", "no theme `off`"),
            ("[[map]]\nmaps = [65, 65]\ntheme = \"field\"", "twice"),
            ("[fallback]\nboss = 14", "song 14"),
            ("[fallback]\nbos = 1", "no theme `bos`"),
            ("[[map]]\nmapz = [65]\ntheme = \"field\"", "mapz"),
            ("[[map]]\nmaps = [65]\ntheme = \"title\"", "title screen"),
            ("[fallback]\ntitle = 1", "title screen"),
        ] {
            let error = parse(text).unwrap_err();
            assert!(error.contains(wanted), "{text}: {error}");
        }
    }

    #[test]
    fn a_theme_may_stand_in_for_another_by_name() {
        let cues = parse(
            "[fallback]
cell = \"menace\"
menace = 12
boss = \"hype\"",
        )
        .unwrap();
        let cell = usize::from(code("cell").unwrap() - 1);
        assert_eq!(cues.fallback[cell], STAND_IN | code("menace").unwrap());
        assert_eq!(cues.fallback[usize::from(code("boss").unwrap() - 1)], STAND_IN | 0x0A);
        // The first themes' item is as it was; the later ones' fallbacks are an item of their own.
        let plain = parse(
            "[fallback]
menace = 12",
        )
        .unwrap();
        assert_eq!(plain.encode().unwrap(), [0, 0, 0, 0, 0, 0, 0, 0, 12, 0, 0, 0, 0, 0]);
        assert_eq!(plain.encode_more(), None);
        assert_eq!(
            cues.encode().unwrap()[..FIRST_THEMES],
            [0, 0, 0, 0, STAND_IN | 0x0A, 0, 0, 0, 12, 0, 0]
        );
        assert_eq!(cues.encode_more(), Some(vec![STAND_IN | 0x09, 0, 0, 0]));
    }

    #[test]
    fn a_stand_in_is_one_step_to_a_known_theme() {
        for (text, wanted) in [
            (
                "[fallback]
cell = \"menac\"",
                "no theme `menac`",
            ),
            (
                "[fallback]
cell = \"title\"",
                "title screen",
            ),
            (
                "[fallback]
cell = \"cell\"",
                "one step",
            ),
            (
                "[fallback]
cell = \"room\"
room = \"tension\"",
                "one step",
            ),
        ] {
            let error = parse(text).unwrap_err();
            assert!(error.contains(wanted), "{text}: {error}");
        }
        // The same over two files, which each parse alone.
        let mut cues = parse(
            "[fallback]
cell = \"menace\"",
        )
        .unwrap();
        cues.merge(
            &parse(
                "[fallback]
menace = \"sad\"",
            )
            .unwrap(),
        )
        .unwrap();
        assert!(cues.stand_ins().unwrap_err().contains("one step"));
    }

    #[test]
    fn cues_of_two_packs_merge_unless_they_disagree() {
        let mut cues = parse(CUES).unwrap();
        cues.merge(&parse("[[map]]\nmaps = [65, 66]\ntheme = \"field\"").unwrap()).unwrap();
        assert_eq!(cues.maps.len(), 3);
        let other = parse("[[map]]\nmaps = [65]\ntheme = \"sad\"").unwrap();
        assert!(cues.merge(&other).unwrap_err().contains("map 65"));
        assert!(cues.merge(&parse("[fallback]\nboss = 3").unwrap()).is_err());
    }

    /// A music pack `id` with a track per `(theme, file)`, each file left in the pack with the head `OggS`.
    fn tracks(id: &str, list: &[(&str, &str)]) -> Pack {
        let mut pack = crate::testing::pack(id, "1.0.0", &[]);
        for &(theme, file) in list {
            pack.manifest.track.push(TrackEntry {
                theme: theme.to_owned(),
                file: file.to_owned(),
                loop_start: None,
                loop_end: None,
                volume: None,
            });
            pack.files.insert(file.to_owned(), b"OggS\0\x02".to_vec());
        }
        pack
    }

    #[test]
    fn a_set_of_good_tracks_is_accepted_and_a_wrong_track_is_refused() {
        let good = [tracks(
            "music.a",
            &[
                ("boss", "b.ogg"),
                ("field", "f.ogg"),
                ("menace", "m.ogg"),
                ("hype", "h.ogg"),
                ("title", "t.ogg"),
            ],
        )];
        assert_eq!(check(&good), []);
        let refused = |packs: &[Pack]| {
            check(packs).iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
        };
        let twice =
            [tracks("music.a", &[("boss", "b.ogg")]), tracks("music.b", &[("boss", "c.ogg")])];
        assert!(refused(&twice).contains("music.a"), "{}", refused(&twice));
        assert!(refused(&[tracks("music.a", &[("bos", "b.ogg")])]).contains("no theme"));
        assert!(refused(&[tracks("music.a", &[("boss", "b.mp3")])]).contains(".ogg"));
        let mut missing = tracks("music.a", &[("boss", "b.ogg")]);
        missing.files.clear();
        assert!(refused(&[missing]).contains("does not hold"));
        let mut wrong = tracks("music.a", &[("boss", "b.ogg")]);
        wrong.files.insert("b.ogg".into(), b"RIFF".to_vec());
        wrong.manifest.track[0].loop_start = Some(Seconds(5000));
        wrong.manifest.track[0].loop_end = Some(Seconds(5000));
        wrong.manifest.music = Some(MusicSettings { bits: Some(2), rate: Some(100) });
        let text = refused(&[wrong]);
        for wanted in ["not an Ogg", "loop_end", "bits", "rate"] {
            assert!(text.contains(wanted), "{wanted}: {text}");
        }
    }

    #[test]
    fn a_pack_of_tracks_alone_does_not_change_the_set_or_the_image_and_cues_do() {
        let rom = crate::testing::rom();
        let story = crate::testing::pack("story.pack", "1.0.0", &[("face", 1, &[1, 2, 3])]);
        let mut cued = story.clone();
        cued.manifest.themes.push(ThemesEntry { file: "themes.toml".into(), chapters: Vec::new() });
        cued.files.insert("themes.toml".into(), CUES.as_bytes().to_vec());
        let music = tracks("music.a", &[("boss", "b.ogg")]);
        assert!(only_tracks(&music.manifest) && !only_tracks(&story.manifest));
        let plain = crate::build(&rom, std::slice::from_ref(&cued), None).unwrap();
        let with = crate::build(&rom, &[cued.clone(), music], None).unwrap();
        assert_eq!((with.set_id, with.crc32), (plain.set_id, plain.crc32));
        let read = |at: u32| with.bytes[crate::image::file_offset(at)];
        let item =
            crate::find(read, crate::Family::Triggers, SLOT).expect("the cues are in the image");
        assert_eq!(read(item + 4), 9, "the fallback of boss");
        let bare = crate::build(&rom, &[story], None).unwrap();
        assert_ne!(bare.set_id, plain.set_id, "the cues are data of the set");
    }

    /// A pack with a `[[themes]]` file per `(file, chapters, text)`.
    fn cued(list: &[(&str, &[&str], &str)]) -> Pack {
        let mut pack = crate::testing::pack("story.pack", "1.0.0", &[("face", 1, &[1, 2, 3])]);
        for &(file, chapters, text) in list {
            pack.manifest.themes.push(ThemesEntry {
                file: file.to_owned(),
                chapters: chapters.iter().map(|id| (*id).to_owned()).collect(),
            });
            pack.files.insert(file.to_owned(), text.as_bytes().to_vec());
        }
        pack
    }

    #[test]
    fn a_themes_file_limited_to_chapters_gives_its_cues_to_their_sessions_alone() {
        let pack = cued(&[
            ("themes.toml", &[], "[fallback]\nboss = 9"),
            ("a.toml", &["a"], "[[scene]]\nscenes = [82]\ntheme = \"recap\""),
            ("b.toml", &["b"], "[[scene]]\nscenes = [82]\ntheme = \"menace\""),
        ]);
        pack.check_cues().unwrap();
        let scene = |chapter| pack.compiled_cues(chapter).unwrap().scenes.get(&82).copied();
        assert_eq!(scene(None), None, "the main story has none of them");
        assert_eq!(scene(Some("a")), code("recap"));
        assert_eq!(scene(Some("b")), code("menace"));
        assert_eq!(scene(Some("c")), None);
        for chapter in [None, Some("a"), Some("b")] {
            assert_eq!(pack.compiled_cues(chapter).unwrap().fallback[4], 9, "{chapter:?}");
        }
        let rom = crate::testing::rom();
        let a = crate::build(&rom, std::slice::from_ref(&pack), Some("a")).unwrap();
        let b = crate::build(&rom, std::slice::from_ref(&pack), Some("b")).unwrap();
        let scene_of = |image: &crate::Image| {
            let read = |at: u32| image.bytes[crate::image::file_offset(at)];
            let item = crate::find(read, crate::Family::Triggers, SLOT).expect("the cues");
            // The fallbacks, no map, one scene.
            let at = item + FIRST_THEMES as u32;
            assert_eq!((read(at), read(at + 1)), (0, 1));
            (read(at + 2), read(at + 3))
        };
        assert_eq!(scene_of(&a), (82, code("recap").unwrap()));
        assert_eq!(scene_of(&b), (82, code("menace").unwrap()));
        // Two files of one session that disagree are refused, whichever session it is.
        let twice = cued(&[
            ("a.toml", &["a"], "[[scene]]\nscenes = [82]\ntheme = \"recap\""),
            ("ab.toml", &["a", "b"], "[[scene]]\nscenes = [82]\ntheme = \"menace\""),
        ]);
        let refused = twice.check_cues().unwrap_err().to_string();
        assert!(refused.contains("scene 82") && refused.contains("ab.toml"), "{refused}");
        let everywhere = cued(&[
            ("a.toml", &["a"], "[[scene]]\nscenes = [82]\ntheme = \"recap\""),
            ("all.toml", &[], "[[scene]]\nscenes = [82]\ntheme = \"menace\""),
        ]);
        assert!(everywhere.check_cues().is_err());
    }

    #[test]
    fn a_themes_entry_without_chapters_writes_as_it_did() {
        #[derive(Deserialize, Serialize)]
        struct File {
            themes: Vec<ThemesEntry>,
        }
        let file: File = toml::from_str("[[themes]]\nfile = \"themes.toml\"").unwrap();
        assert_eq!(file.themes[0].chapters, Vec::<String>::new());
        assert_eq!(toml::to_string(&file).unwrap(), "[[themes]]\nfile = \"themes.toml\"\n");
    }

    #[test]
    fn a_track_parses_with_times_in_seconds_whole_or_not() {
        #[derive(Deserialize, Serialize)]
        struct File {
            track: Vec<TrackEntry>,
        }
        let file: File = toml::from_str(
            "[[track]]\ntheme = \"boss\"\nfile = \"b.ogg\"\nloop_start = 2\nloop_end = 61.25\nvolume = 80",
        )
        .unwrap();
        let track = &file.track[0];
        assert_eq!((track.loop_start, track.loop_end), (Some(Seconds(2000)), Some(Seconds(61250))));
        let again: File = toml::from_str(&toml::to_string(&file).unwrap()).unwrap();
        assert_eq!(again.track, file.track);
        assert!(
            toml::from_str::<File>("[[track]]\ntheme=\"a\"\nfile=\"b\"\nloop_start=-1").is_err()
        );
    }
}
