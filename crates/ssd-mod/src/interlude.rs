//! The checks of the interludes of a set (`docs/mods/scenes.md`, "Interludes"): a scene played inside a story battle. The
//! scene a `battle.interlude` names must be a `[[scene]]` of the set, in a session the naming scene is in; such a scene
//! holds only the commands that make sense inside a battle; and the commands that change a battle (`battle.hp`,
//! `battle.ki`, `battle.end`) stand only in such a scene.

use crate::{Pack, PackError};
use std::collections::BTreeMap;

/// The commands a scene played inside a battle may hold.
pub const COMMANDS: [&str; 14] = [
    "end",
    "text",
    "wait",
    "setflag",
    "clrflag",
    "flagx.set",
    "flagx.clear",
    "still",
    "still.off",
    "theme",
    "battle.form",
    "battle.hp",
    "battle.ki",
    "battle.end",
];

/// The commands only such a scene holds.
const INSIDE_ONLY: [&str; 3] = ["battle.hp", "battle.ki", "battle.end"];

/// Whether two scopes share a session: an empty scope is every chapter's.
fn overlaps(a: &[String], b: &[String]) -> bool {
    a.is_empty() || b.is_empty() || a.iter().any(|chapter| b.contains(chapter))
}

/// The refusals of the interludes of `packs`.
pub(crate) fn check(packs: &[Pack]) -> Vec<PackError> {
    let refused = |pack: &Pack, file: &str, message: String| PackError::Manifest {
        path: format!("{}: {file}", pack.manifest.pack.id),
        message,
    };
    // The scenes of the set by id, each with its scope; and the scenes an interlude names, each with the naming scene's scope.
    let mut scenes: BTreeMap<u8, Vec<&[String]>> = BTreeMap::new();
    let mut named: BTreeMap<u8, Vec<&[String]>> = BTreeMap::new();
    let mut errors = Vec::new();
    for pack in packs {
        for entry in &pack.manifest.scene {
            let Ok(id) = u8::try_from(entry.id) else { continue };
            scenes.entry(id).or_default().push(&entry.chapters);
            // (a scene that does not assemble is refused by its own check)
            let Ok(Some(script)) = pack.scene(entry) else { continue };
            for (op, operands) in script.commands() {
                if op.keyword == "battle.interlude"
                    && let Some(&scene) = operands.first()
                {
                    named.entry(scene).or_default().push(&entry.chapters);
                }
            }
        }
    }
    for pack in packs {
        for entry in &pack.manifest.scene {
            let Ok(Some(script)) = pack.scene(entry) else { continue };
            for (op, operands) in script.commands() {
                if op.keyword == "battle.interlude"
                    && let Some(&scene) = operands.first()
                    && !scenes.get(&scene).is_some_and(|scopes| {
                        scopes.iter().any(|scope| overlaps(scope, &entry.chapters))
                    })
                {
                    errors.push(refused(
                        pack,
                        &entry.file,
                        format!("`battle.interlude` plays scene {scene}, which no [[scene]] of its sessions gives"),
                    ));
                }
            }
            let Ok(id) = u8::try_from(entry.id) else { continue };
            let inside = named
                .get(&id)
                .is_some_and(|scopes| scopes.iter().any(|scope| overlaps(scope, &entry.chapters)));
            for (op, _) in script.commands() {
                let keyword = op.keyword;
                if inside && !COMMANDS.contains(&keyword) {
                    errors.push(refused(
                        pack,
                        &entry.file,
                        format!(
                            "scene {id} is played inside a battle, where `{keyword}` does nothing: it may hold `{}`",
                            COMMANDS.join("`, `")
                        ),
                    ));
                    break;
                }
                if !inside && INSIDE_ONLY.contains(&keyword) {
                    errors.push(refused(
                        pack,
                        &entry.file,
                        format!(
                            "`{keyword}` is for a scene played inside a battle, and no `battle.interlude` plays scene {id}"
                        ),
                    ));
                    break;
                }
            }
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use crate::testing::{pack, rom};
    use crate::{CheckOptions, Pack, SceneEntry, check_set};

    fn with_scenes(scenes: &[(u16, &str, &[&str])]) -> Pack {
        let mut made = pack("battle.pack", "1.0.0", &[]);
        for &(id, text, chapters) in scenes {
            let file = format!("scenes/{id}.scene");
            made.manifest.scene.push(SceneEntry {
                id,
                file: file.clone(),
                chapters: chapters.iter().map(|&c| c.to_owned()).collect(),
            });
            made.files.insert(file, text.as_bytes().to_vec());
        }
        made
    }

    fn refusals(packs: &[Pack]) -> String {
        match check_set(&rom(), packs, CheckOptions::default()) {
            Ok(()) => String::new(),
            Err(errors) => errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "),
        }
    }

    const FIGHT: &str = "scene fight:\n    battle.interlude 83, round, 1, 0\n    battle.lose 1, $00, won, won\nwon:\n    end\n";

    #[test]
    fn an_interlude_plays_a_scene_the_set_gives_with_the_commands_of_a_battle() {
        let inside = "scene inside:\n    still 1, left\n    text 400\n    wait 30\n    battle.form 0, 106\n    \
                      battle.hp enemy, 0, 50\n    battle.ki party, 7, 100\n    theme off\n    setflag 3\n    \
                      flagx.set 9\n    still.off\n    battle.end lost\n    end\n";
        let found = refusals(&[with_scenes(&[(82, FIGHT, &[]), (83, inside, &[])])]);
        // The still and the message are the other checks' (no [[still]], no message 400 in this pack).
        assert!(!found.contains("interlude") && !found.contains("inside a battle"), "{found}");
    }

    #[test]
    fn an_interlude_of_a_scene_that_is_not_there_is_refused() {
        let found = refusals(&[with_scenes(&[(82, FIGHT, &[])])]);
        assert!(found.contains("plays scene 83, which no [[scene]]"), "{found}");
        // Nor in another chapter's session.
        let found = refusals(&[with_scenes(&[
            (82, FIGHT, &["one"]),
            (83, "scene i:\n    end\n", &["two"]),
        ])]);
        assert!(found.contains("plays scene 83"), "{found}");
    }

    #[test]
    fn a_scene_played_inside_a_battle_holds_only_the_commands_of_one() {
        let inside = "scene inside:\n    text 400\n    gomap 0, 5, 0, 0\n    end\n";
        let found = refusals(&[with_scenes(&[(82, FIGHT, &[]), (83, inside, &[])])]);
        assert!(
            found.contains("scene 83 is played inside a battle, where `gomap` does nothing"),
            "{found}"
        );
    }

    #[test]
    fn the_commands_that_change_a_battle_stand_only_in_an_interlude() {
        for command in ["battle.hp enemy, 0, 50", "battle.ki party, 1, 0", "battle.end won"] {
            let scene = format!("scene s:\n    {command}\n    end\n");
            let found = refusals(&[with_scenes(&[(82, &scene, &[])])]);
            assert!(found.contains("no `battle.interlude` plays scene 82"), "{command}: {found}");
        }
    }
}
