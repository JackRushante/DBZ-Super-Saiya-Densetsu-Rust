//! `xtask mod-object-art <pack>`: a placeholder picture for each `[[object]]` of a pack whose portrait is missing, so that
//! the pack can be checked and played before its art is made. A placeholder is a flat shaded disc, its colour by the
//! object's id: nothing of the game is in it. A picture that exists is never written over. Like the other art of a pack
//! it is not tracked: inside a repository it is written only where git ignores it.

use crate::mod_map_art::tracked_by_git;
use anyhow::{Context as _, bail};
use std::path::Path;

/// The side of an object's portrait (`docs/mods/tables.md`, "Objects").
const SIDE: u32 = 128;
/// The colours of the discs, taken in turn by id.
const COLOURS: [[u8; 3]; 4] = [[80, 170, 80], [210, 90, 80], [80, 120, 210], [210, 170, 60]];

/// The RGBA pixels of the placeholder of object `id`: a disc, lit from the top, on a transparent ground.
fn picture(id: u8) -> Vec<u8> {
    let colour = COLOURS[usize::from(id) % COLOURS.len()];
    let side = i64::from(SIDE);
    let mut pixels = Vec::new();
    for y in 0..side {
        for x in 0..side {
            let (dx, dy) = (2 * x + 1 - side, 2 * y + 1 - side);
            if dx * dx + dy * dy > (side - 16) * (side - 16) {
                pixels.extend([0; 4]);
                continue;
            }
            // Brighter at the top: from 5/4 to 3/4 of the colour.
            let light = 160 - 64 * y / side;
            pixels.extend(colour.map(|channel| (i64::from(channel) * light / 128).min(255) as u8));
            pixels.push(255);
        }
    }
    pixels
}

fn encode(pixels: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, SIDE, SIDE);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(pixels)?;
    Ok(bytes)
}

/// Writes the missing portraits of the objects of the pack folder `pack` and returns their names.
///
/// # Errors
///
/// A folder that is not a pack, a tables file that does not read, a destination inside a repository that git does not
/// ignore, or a file that cannot be written.
pub fn run(pack: &Path) -> anyhow::Result<Vec<String>> {
    let found = ssd_mod::Pack::from_dir(pack)?;
    let mut written = Vec::new();
    for entry in &found.manifest.tables {
        let path = pack.join(&entry.file);
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        for row in ssd_mod::tables::objects(&text)? {
            let to = std::path::absolute(pack.join(&row.portrait))?;
            if to.exists() {
                continue;
            }
            if tracked_by_git(&to)? {
                bail!("{} is in a repository that does not ignore it", to.display());
            }
            if let Some(folder) = to.parent() {
                std::fs::create_dir_all(folder)
                    .with_context(|| format!("cannot create {}", folder.display()))?;
            }
            std::fs::write(&to, encode(&picture(row.id))?)
                .with_context(|| format!("cannot write {}", to.display()))?;
            written.push(row.portrait);
        }
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_missing_portrait_is_written_once_and_one_that_exists_is_kept() {
        let dir = std::env::temp_dir().join(format!("ssd-mod-object-art-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = "[pack]\nid = \"test.pack\"\nname = \"T\"\nversion = \"1.0.0\"\ngame = \"00000000\"\n\
                        [[tables]]\nfile = \"tables.toml\"\n";
        let object = |id: u8, portrait: &str| {
            format!(
                "[[object]]\nid = {id}\nname = \"Bean\"\nattributes = 0xC8\nhelp = [\"Heals\"]\n\
                 portrait = \"{portrait}\"\neffect_like = 8\n"
            )
        };
        let tables = object(40, "art/a.png") + &object(41, "art/b.png");
        std::fs::write(dir.join("pack.toml"), manifest).unwrap();
        std::fs::write(dir.join("tables.toml"), tables).unwrap();
        std::fs::create_dir_all(dir.join("art")).unwrap();
        std::fs::write(dir.join("art/b.png"), b"mine").unwrap();
        assert_eq!(run(&dir).unwrap(), ["art/a.png"]);
        let made = std::fs::read(dir.join("art/a.png")).unwrap();
        let side = SIDE as usize;
        assert_eq!(ssd_mod::derive::png_size(&made).unwrap(), (side, side));
        assert_eq!(std::fs::read(dir.join("art/b.png")).unwrap(), b"mine");
        assert!(run(&dir).unwrap().is_empty(), "a second run has nothing to make");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
