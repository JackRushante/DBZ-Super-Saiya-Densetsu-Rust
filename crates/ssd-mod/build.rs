//! Says whether the story pack's drawings are there: they are not in the repository (`docs/mods/writing-a-chapter.md`),
//! and the tests that build the whole pack are skipped without them.

use std::path::Path;

fn main() {
    let pack = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
    let has_png = |folder: &str| {
        std::fs::read_dir(pack.join(folder)).is_ok_and(|entries| {
            entries.flatten().any(|entry| entry.path().extension().is_some_and(|ext| ext == "png"))
        })
    };
    println!("cargo::rustc-check-cfg=cfg(story_drawings)");
    println!("cargo::rerun-if-changed={}", pack.display());
    println!("cargo::rerun-if-changed={}", pack.join("tiles/airtown").display());
    if pack.join("art/hd").is_dir() && has_png("tiles/airtown") {
        println!("cargo::rustc-cfg=story_drawings");
    }
}
