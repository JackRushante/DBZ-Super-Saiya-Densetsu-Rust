//! A pack is a file anyone can make: what it names must stay inside its own folder, and what it holds must not fill the
//! memory.

use ssd_mod::{Pack, PackError};
use std::io::Write;
use std::path::{Path, PathBuf};

fn zip_of(dir: &Path, entries: &[(&str, &[u8])]) -> PathBuf {
    let path = dir.join("hostile.ssdpack");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for (name, bytes) in entries {
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file(*name, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
    path
}

fn manifest(id: &str, version: &str, more: &str) -> String {
    format!(
        "[pack]\nid = \"{id}\"\nname = \"x\"\nversion = \"{version}\"\ngame = \"00000000\"\n{more}"
    )
}

fn refused(manifest: &str) -> PackError {
    let dir = tempfile::tempdir().unwrap();
    let zip = zip_of(dir.path(), &[("pack.toml", manifest.as_bytes())]);
    let by_manifest = Pack::read_manifest(&zip).unwrap_err();
    assert_eq!(Pack::from_zip(&zip).unwrap_err(), by_manifest);
    by_manifest
}

#[test]
fn an_id_or_a_version_that_would_leave_the_mods_folder_is_refused_before_any_use() {
    for id in ["../../evil", "..", "C:\\\\evil", "/etc/evil", "con", "nul.pack"] {
        assert!(matches!(refused(&manifest(id, "1.0.0", "")), PackError::BadId { .. }), "{id}");
    }
    for version in ["../../evil", "1.0.0/..", "1"] {
        let error = refused(&manifest("some.pack", version, ""));
        assert!(matches!(error, PackError::BadVersion { .. }), "{version}: {error}");
    }
}

#[test]
fn a_file_name_that_leaves_the_pack_is_refused() {
    for name in ["../../a.png", "C:/a.png", "//host/share/a.png"] {
        let more = format!("[[face]]\nid = 1\nhd = \"{name}\"\n");
        let error = refused(&manifest("some.pack", "1.0.0", &more));
        assert!(matches!(error, PackError::Manifest { .. }), "{name}: {error}");
    }
}

#[test]
fn a_pack_for_a_later_game_says_to_update_the_game() {
    let more = "needs_game = \"99.0.0\"\n[[something_new]]\nfile = \"a\"\n";
    let error = refused(&manifest("some.pack", "1.0.0", more));
    assert!(error.to_string().contains("update the game"), "{error}");
    let dir = tempfile::tempdir().unwrap();
    let text = manifest("some.pack", "1.0.0", "needs_game = \"0.7.0\"\n");
    Pack::from_zip(&zip_of(dir.path(), &[("pack.toml", text.as_bytes())])).unwrap();
}

#[test]
fn a_zip_that_inflates_past_the_memory_it_may_take_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let text = manifest("some.pack", "1.0.0", "[[face]]\nid = 1\nhd = \"a.png\"\n");
    let bomb = vec![0_u8; (256 << 20) + 1];
    let zip = zip_of(dir.path(), &[("pack.toml", text.as_bytes()), ("a.png", &bomb)]);
    let error = Pack::from_zip(&zip).unwrap_err();
    assert!(error.to_string().contains("larger than"), "{error}");
}

#[test]
fn a_picture_with_an_enormous_size_in_its_header_is_refused_without_its_memory() {
    // A PNG header that says 60000 x 60000 RGBA, and no pixels.
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, 60_000, 60_000);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_chunk(png::chunk::IDAT, &[0x78, 0x9C, 0x03, 0x00]).unwrap();
    }
    let error = ssd_mod::derive::read_png(&png).unwrap_err();
    assert!(error.to_string().contains("too large"), "{error}");
}
