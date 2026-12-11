//! Scene stills (`[[still]]`, `docs/mods/art.md`, "Scene stills"): a picture of a pack shown full screen by a pack's
//! scene (`still <id>, <pan>` and `still.off`), with the dialogue over it. The game does not draw it: the scene's
//! commands keep its state in work RAM ([`State`], at [`STATE`]), and the Enhanced picture draws it from there.

use crate::{Pack, PackError, derive, overlaps};
use std::collections::BTreeMap;

/// Where the state of the still on screen is in work RAM: [`STATE_LEN`] bytes of the upper work RAM that no routine of
/// the game writes. The marker `SSDi`, the still's id, its pan, whether it is leaving, its fade level and its age (a
/// word, low byte first).
pub const STATE: u32 = 0x7F_F9F0;
/// The bytes of [`STATE`].
pub const STATE_LEN: usize = 10;
/// The marker of a still on screen: without it there is none.
pub const MARKER: [u8; 4] = *b"SSDi";
/// The frames a still takes to fade in over the field, and to fade out.
pub const FADE_FRAMES: u8 = 30;
/// The frames a pan takes from one side of the picture to the other; the still then stays there.
pub const PAN_FRAMES: u16 = 600;
/// The smallest picture of a still: a screen of 256 x 224 game pixels at 4x.
pub const MIN_SIZE: (usize, usize) = (1024, 896);
/// The largest side of a still's picture.
pub const MAX_SIDE: usize = 4096;

/// The way the view moves across a still. The values are the bytes of the scene command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pan {
    /// The view stays in the middle.
    None = 0,
    /// From the picture's left side to its right.
    Right = 1,
    /// From the right side to the left.
    Left = 2,
    /// From the bottom to the top.
    Up = 3,
    /// From the top to the bottom.
    Down = 4,
    /// The view rests on the picture's top.
    Top = 5,
}

/// Every pan, at its value, with the word the scene language names it by.
const PANS: [(Pan, &str); 6] = [
    (Pan::None, "none"),
    (Pan::Right, "right"),
    (Pan::Left, "left"),
    (Pan::Up, "up"),
    (Pan::Down, "down"),
    (Pan::Top, "top"),
];

impl Pan {
    /// The pan the scene language names `word`.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        PANS.iter().find(|(_, name)| *name == word).map(|&(pan, _)| pan)
    }

    /// The pan of the byte `value`; [`Pan::None`] for any value that is none.
    #[must_use]
    pub fn from_value(value: u8) -> Self {
        PANS.get(usize::from(value)).map_or(Self::None, |&(pan, _)| pan)
    }
}

/// The still on screen, as work RAM holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    /// The `[[still]]` shown.
    pub id: u8,
    pub pan: Pan,
    /// `still.off` was run: the still fades out.
    pub leaving: bool,
    /// How much of the still shows over the field: 0 to [`FADE_FRAMES`].
    pub level: u8,
    /// The frames the pan has run, up to [`PAN_FRAMES`].
    pub age: u16,
}

impl State {
    /// The state `still id, pan` leaves: the new picture starts its pan. It fades in from the field; over a still
    /// already on screen it keeps that one's level, so the picture changes in a cut.
    #[must_use]
    pub fn show(shown: Option<Self>, id: u8, pan: Pan) -> Self {
        Self { id, pan, leaving: false, level: shown.map_or(0, |still| still.level), age: 0 }
    }

    /// The state `still.off` leaves.
    #[must_use]
    pub fn leave(self) -> Self {
        Self { leaving: true, ..self }
    }

    /// The state a frame of the scene later; `None` once a still that leaves is gone. A still at rest stays as it is.
    #[must_use]
    pub fn tick(self) -> Option<Self> {
        let age = self.age.saturating_add(1).min(PAN_FRAMES);
        let level = if self.leaving {
            self.level.saturating_sub(1)
        } else {
            self.level.saturating_add(1).min(FADE_FRAMES)
        };
        (level > 0).then_some(Self { level, age, ..self })
    }

    /// The bytes at [`STATE`].
    #[must_use]
    pub fn to_bytes(self) -> [u8; STATE_LEN] {
        let [a, b, c, d] = MARKER;
        let [low, high] = self.age.to_le_bytes();
        [a, b, c, d, self.id, self.pan as u8, u8::from(self.leaving), self.level, low, high]
    }

    /// The state the bytes at [`STATE`] hold; `None` without the marker.
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let &[a, b, c, d, id, pan, leaving, level, low, high] = bytes else { return None };
        ([a, b, c, d] == MARKER).then(|| Self {
            id,
            pan: Pan::from_value(pan),
            leaving: leaving != 0,
            level: level.min(FADE_FRAMES),
            age: u16::from_le_bytes([low, high]),
        })
    }
}

/// The refusals of the stills of a set: each picture is in its pack, a PNG or WebP of a still's size (its header
/// says); an id is given once in a session; and a scene shows only a still the set gives in a session of the scene.
pub(crate) fn check(packs: &[Pack]) -> Vec<PackError> {
    let mut errors = Vec::new();
    // The packs that give each id so far, each with the scope of its entry.
    let mut given: BTreeMap<u8, Vec<(&str, &[String])>> = BTreeMap::new();
    for pack in packs {
        let id = pack.manifest.pack.id.as_str();
        for entry in &pack.manifest.still {
            let refused = |detail: String| PackError::Art {
                pack: id.to_owned(),
                file: entry.file.clone(),
                detail,
            };
            let earlier = given.entry(entry.id).or_default();
            if let Some((first, _)) =
                earlier.iter().find(|(_, scope)| overlaps(scope, &entry.chapters))
            {
                errors.push(refused(if *first == id {
                    format!("still {} is given twice", entry.id)
                } else {
                    format!("still {} is given by the packs `{first}` and `{id}`", entry.id)
                }));
            }
            earlier.push((id, &entry.chapters));
            let Some(head) = pack.picture_head(&entry.file) else {
                errors
                    .push(PackError::MissingFile { pack: id.to_owned(), file: entry.file.clone() });
                continue;
            };
            match derive::picture_size(head) {
                Ok((width, height))
                    if (MIN_SIZE.0..=MAX_SIDE).contains(&width)
                        && (MIN_SIZE.1..=MAX_SIDE).contains(&height) => {}
                Ok((width, height)) => errors.push(refused(format!(
                    "the picture is {width} x {height} pixels: a still is {} x {} to {MAX_SIDE} x {MAX_SIDE}",
                    MIN_SIZE.0, MIN_SIZE.1
                ))),
                Err(error) => errors.push(refused(error.to_string())),
            }
        }
    }
    for pack in packs {
        for entry in &pack.manifest.scene {
            // (a scene that does not assemble is refused by its own check)
            let Ok(Some(script)) = pack.scene(entry) else { continue };
            let shown = script.commands().filter(|(op, _)| op.keyword == "still");
            for still in shown.filter_map(|(_, operands)| operands.first()) {
                // A still given in a session the scene is in.
                let shared = |(_, scope): &(&str, &[String])| overlaps(scope, &entry.chapters);
                if !given.get(still).is_some_and(|by| by.iter().any(shared)) {
                    errors.push(PackError::Art {
                        pack: pack.manifest.pack.id.clone(),
                        file: entry.file.clone(),
                        detail: format!("the scene shows still {still}, which no [[still]] gives"),
                    });
                }
            }
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{flat, pack, png, rom};
    use crate::{CheckOptions, Pack, StillArt, StillEntry, build, check_set};

    #[test]
    fn a_state_goes_to_its_bytes_and_back_and_without_the_marker_there_is_none() {
        let state = State { id: 7, pan: Pan::Down, leaving: true, level: 12, age: 0x0201 };
        assert_eq!(state.to_bytes(), [b'S', b'S', b'D', b'i', 7, 4, 1, 12, 1, 2]);
        assert_eq!(State::from_bytes(&state.to_bytes()), Some(state));
        let mut unmarked = state.to_bytes();
        unmarked[0] = 0;
        assert_eq!(State::from_bytes(&unmarked), None);
    }

    #[test]
    fn a_still_fades_in_pans_to_its_end_and_fades_out_to_nothing() {
        let mut state = State::show(None, 3, Pan::Right);
        assert_eq!((state.level, state.age, state.leaving), (0, 0, false));
        for _ in 0..FADE_FRAMES {
            state = state.tick().unwrap();
        }
        assert_eq!((state.level, state.age), (FADE_FRAMES, u16::from(FADE_FRAMES)));
        for _ in 0..PAN_FRAMES {
            state = state.tick().unwrap();
        }
        // Both stop, so a still at rest is the same state frame after frame.
        assert_eq!((state.level, state.age), (FADE_FRAMES, PAN_FRAMES));
        assert_eq!(state.tick(), Some(state));
        let mut going = state.leave();
        for frame in 1..FADE_FRAMES {
            going = going.tick().unwrap();
            assert_eq!((going.level, going.leaving), (FADE_FRAMES - frame, true));
        }
        assert_eq!(going.tick(), None, "gone");
    }

    #[test]
    fn a_still_over_another_cuts_to_the_new_picture() {
        let old = State { id: 1, pan: Pan::Left, leaving: true, level: 20, age: 300 };
        let new = State::show(Some(old), 2, Pan::None);
        assert_eq!(new, State { id: 2, pan: Pan::None, leaving: false, level: 20, age: 0 });
    }

    #[test]
    fn the_pans_have_their_words() {
        let words = ["none", "right", "left", "up", "down"];
        for (value, word) in words.into_iter().enumerate() {
            let pan = Pan::from_word(word).unwrap();
            assert_eq!(pan as usize, value, "{word}");
            assert_eq!(Pan::from_value(value as u8), pan);
        }
        assert_eq!(Pan::from_word("north"), None);
        assert_eq!(Pan::from_value(9), Pan::None);
    }

    /// A pack with the stills `(id, file, width, height)`.
    fn with_stills(id: &str, stills: &[(u8, &str, u32, u32)]) -> Pack {
        let mut made = pack(id, "1.0.0", &[]);
        for &(still, file, width, height) in stills {
            made.manifest.still.push(StillEntry { id: still, file: file.into(), chapters: vec![] });
            let pixels = flat(width, height, [9, 99, 199]);
            made.files.insert(file.into(), png(width, height, &pixels));
        }
        made
    }

    fn refusals(packs: &[Pack]) -> String {
        match check_set(&rom(), packs, CheckOptions::default()) {
            Ok(()) => String::new(),
            Err(errors) => errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "),
        }
    }

    #[test]
    fn a_still_is_listed_in_the_image_and_a_pack_without_stills_has_none() {
        let packs = [with_stills("still.pack", &[(3, "city.png", 1024, 896)])];
        assert_eq!(refusals(&packs), "");
        let image = build(&rom(), &packs, None).unwrap();
        assert_eq!(
            image.stills,
            [StillArt { pack: "still.pack".into(), id: 3, file: "city.png".into() }]
        );
        let plain = build(&rom(), &[pack("plain.pack", "1.0.0", &[])], None).unwrap();
        assert_eq!(plain.stills, []);
        // The picture is for the Enhanced picture only: the game's image does not change.
        let bare = build(&rom(), &[pack("still.pack", "1.0.0", &[])], None).unwrap();
        assert_eq!(image.bytes, bare.bytes);
    }

    #[test]
    fn a_still_limited_to_a_chapter_is_only_in_its_session() {
        let mut made = with_stills("still.pack", &[(3, "city.png", 1024, 896)]);
        made.manifest.still[0].chapters = vec!["c1".into()];
        let packs = [made];
        assert_eq!(build(&rom(), &packs, None).unwrap().stills, []);
        assert_eq!(build(&rom(), &packs, Some("c1")).unwrap().stills.len(), 1);
        assert!(refusals(&packs).contains("no pack of the set offers"), "{}", refusals(&packs));
    }

    #[test]
    fn a_still_needs_its_picture_at_least_a_screen_large() {
        let mut missing = with_stills("still.pack", &[(3, "city.png", 1024, 896)]);
        missing.files.remove("city.png");
        assert!(refusals(&[missing]).contains("city.png"));
        for (width, height) in [(1020, 896), (1024, 892), (4100, 896)] {
            let found = refusals(&[with_stills("still.pack", &[(3, "c.png", width, height)])]);
            assert!(found.contains(&format!("{width} x {height}")), "{found}");
        }
        let mut text = with_stills("still.pack", &[(3, "city.png", 1024, 896)]);
        text.files.insert("city.png".into(), b"not a picture".to_vec());
        assert!(refusals(&[text]).contains("city.png"));
    }

    #[test]
    fn a_still_id_is_given_once_in_a_session() {
        let twice = with_stills("still.pack", &[(3, "a.png", 1024, 896), (3, "b.png", 1024, 896)]);
        assert!(refusals(&[twice]).contains("still 3 is given twice"));
        let a = with_stills("a.pack", &[(3, "a.png", 1024, 896)]);
        let b = with_stills("b.pack", &[(3, "b.png", 1024, 896)]);
        let found = refusals(&[a, b]);
        assert!(found.contains("a.pack") && found.contains("b.pack"), "{found}");
    }

    #[test]
    fn a_scene_may_only_show_a_still_the_set_gives() {
        let mut made = with_stills("still.pack", &[(3, "city.png", 1024, 896)]);
        let file = "scenes/s.scene".to_owned();
        made.manifest.scene.push(crate::SceneEntry {
            id: 82,
            file: file.clone(),
            chapters: Vec::new(),
        });
        made.files.insert(file.clone(), b"scene s:\n    still 3, left\n    end\n".to_vec());
        assert_eq!(refusals(std::slice::from_ref(&made)), "");
        made.files.insert(file, b"scene s:\n    still 4, left\n    end\n".to_vec());
        let found = refusals(&[made]);
        assert!(found.contains("still 4") && found.contains("[[still]]"), "{found}");
    }
}
