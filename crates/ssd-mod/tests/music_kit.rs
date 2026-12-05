//! The players' music pack kit (`tools/music-kit`) knows the themes the game knows.

use ssd_mod::music::THEMES;
use std::collections::BTreeSet;
use std::path::Path;

fn kit(file: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/music-kit").join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The words of the rest of the first line that starts with `start`, without quotes and commas.
fn list(text: &str, start: &str) -> BTreeSet<String> {
    let line = text.lines().find_map(|line| line.strip_prefix(start)).expect(start);
    line.split(|c: char| !c.is_ascii_lowercase())
        .filter(|w| !w.is_empty())
        .map(Into::into)
        .collect()
}

#[test]
fn the_scripts_and_the_readme_name_every_theme() {
    let themes: BTreeSet<String> = THEMES.iter().map(|&theme| theme.to_owned()).collect();
    assert_eq!(list(&kit("make-music-pack.ps1"), "$themes = "), themes);
    assert_eq!(list(&kit("make-music-pack.sh"), "themes="), themes);
    let readme = kit("README.txt");
    for theme in THEMES {
        let row = format!("  {theme} ");
        assert!(readme.lines().any(|line| line.starts_with(&row)), "no line for `{theme}`");
    }
}
