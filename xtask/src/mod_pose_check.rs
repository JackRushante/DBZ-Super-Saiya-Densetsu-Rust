//! `mod-pose-check <pack folder> --pack <installed HD pack>`: every battle pose of every unit the chapters of a data
//! pack fight with, decoded from the ROM, looked up as the Enhanced renderer looks it up. Fails when a pose has no HD
//! art, and so shows the original's sprite (the HD pack holds none and no `[[pose_stand_in]]` gives it another
//! pose's), or when a unit with pose variants of its own is drawn as the unit it borrows its picture from
//! (`docs/mods/art.md`, "Poses without art").
//!
//! The units of a chapter: those of its groups and unit tables, the units its party and cast are, and those its pose
//! variants name. A close-up alone does not give a unit poses of its own.

use crate::hd_catalogue::{decode, scripts};
use anyhow::Context;
use ssd_hd::pack::Pack;
use ssd_hd::resolve::{PoseRef, Resolver};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::OnceLock;

/// The unit of each character (12 bytes).
const PARTY_UNIT_IDS: u32 = 0x00_8AE5;

/// What the files of a pack say about the units of one chapter.
#[derive(Debug, Default)]
struct Cast {
    party: BTreeSet<u8>,
    enemies: BTreeSet<u8>,
}

/// A unit's poses that are not as they should be, each as `pose N`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Findings {
    pub poses: usize,
    pub original: Vec<usize>,
    pub borrowed: Vec<usize>,
}

/// For each chapter, the findings of each unit by unit and side (`party` or `enemy`).
pub type Report = BTreeMap<String, BTreeMap<(u8, &'static str), Findings>>;

fn number(table: &toml::Value, key: &str) -> Option<u8> {
    table.get(key)?.as_integer().and_then(|n| u8::try_from(n).ok())
}

fn tables<'a>(value: &'a toml::Value, key: &str) -> &'a [toml::Value] {
    value.get(key).and_then(toml::Value::as_array).map_or(&[], Vec::as_slice)
}

fn read(path: &Path) -> anyhow::Result<toml::Value> {
    let text = std::fs::read_to_string(path).with_context(|| path.display().to_string())?;
    toml::from_str(&text).with_context(|| path.display().to_string())
}

/// The pose variants of the pack in `dir` whose picture is not their pose's box grown by their margin: the renderer
/// does not draw them, and the pose shows the art of the unit it borrows.
///
/// # Errors
///
/// A pack or a picture that cannot be read.
pub fn wrong_sizes(dir: &Path, hd: &Path) -> anyhow::Result<Vec<String>> {
    let mods = ssd_mod::Pack::open(dir)?;
    let art = Pack::open(hd)?;
    let boxes: BTreeMap<&str, (usize, usize)> = art
        .art
        .objects()
        .iter()
        .map(|o| (o.id.as_str(), (usize::from(o.width), usize::from(o.height))))
        .collect();
    let mut found = Vec::new();
    for entry in &mods.manifest.pose_variant {
        let path = dir.join(&entry.file);
        let Some(&size) = boxes.get(entry.art.as_str()) else { continue };
        if !path.is_file() {
            continue;
        }
        let bytes = std::fs::read(&path).with_context(|| path.display().to_string())?;
        let picture =
            ssd_mod::derive::read_png(&bytes).with_context(|| path.display().to_string())?;
        let wanted = variant_size(size, entry.margin);
        if (picture.width, picture.height) != wanted {
            found.push(format!(
                "{} ({}): {} is {} x {}, not {} x {} (margin {})",
                entry.art,
                entry.when,
                entry.file,
                picture.width,
                picture.height,
                wanted.0,
                wanted.1,
                entry.margin
            ));
        }
    }
    Ok(found)
}

/// The size of the picture of a variant of a pose `width` x `height` game pixels, with `margin` art pixels.
fn variant_size((width, height): (usize, usize), margin: u32) -> (usize, usize) {
    let grown = 2 * margin as usize;
    (width * 4 + grown, height * 4 + grown)
}

/// Checks the units of each chapter of the pack in `dir`.
///
/// # Errors
///
/// A pack, a ROM or an HD pack that cannot be read.
pub fn run(rom: &[u8], dir: &Path, hd: &Path) -> anyhow::Result<Report> {
    let mods = ssd_mod::Pack::open(dir)?;
    let manifest = &mods.manifest;
    let art = Pack::open(hd)?;
    let view = decode::Rom::new(rom)?;
    let used = scripts::static_poses(view)?;
    let ids = view.view().slice(PARTY_UNIT_IDS, 12).context("party_unit_ids")?.to_vec();

    // The picture each unit borrows, by unit, and the groups and units of each tables file
    let mut like: BTreeMap<u8, u8> = BTreeMap::new();
    let files: Vec<(toml::Value, &[String])> = manifest
        .tables
        .iter()
        .map(|entry| Ok((read(&dir.join(&entry.file))?, entry.chapters.as_slice())))
        .collect::<anyhow::Result<_>>()?;
    for (file, _) in &files {
        for unit in tables(file, "unit") {
            if let (Some(id), Some(other)) = (number(unit, "id"), number(unit, "sprite_like")) {
                like.insert(id, other);
            }
        }
    }

    let mut report = BTreeMap::new();
    for entry in &manifest.chapters {
        for chapter in tables(&read(&dir.join(&entry.file))?, "chapter") {
            let id = chapter.get("id").and_then(toml::Value::as_str).context("a chapter's id")?;
            let applies = |chapters: &[String]| ssd_mod::applies(chapters, Some(id));
            let mut cast = Cast::default();
            let slots: BTreeMap<u8, u8> = tables(chapter, "cast")
                .iter()
                .filter_map(|slot| Some((number(slot, "slot")?, number(slot, "unit")?)))
                .collect();
            let members = tables(chapter, "party").iter().filter_map(|m| number(m, "character"));
            let roster = tables(chapter, "roster")
                .iter()
                .filter_map(|c| c.as_integer().and_then(|n| u8::try_from(n).ok()));
            for character in members.chain(roster) {
                let own = ids.get(usize::from(character)).copied();
                cast.party.extend(slots.get(&character).copied().or(own));
            }
            for (file, chapters) in &files {
                if !applies(chapters) {
                    continue;
                }
                for group in tables(file, "group") {
                    let units = tables(group, "units").iter().filter_map(toml::Value::as_integer);
                    cast.enemies.extend(units.filter_map(|n| u8::try_from(n).ok()));
                }
                cast.enemies.extend(tables(file, "unit").iter().filter_map(|u| number(u, "id")));
            }
            let own: BTreeSet<(u8, &str)> = manifest
                .pose_variant
                .iter()
                .filter(|v| applies(&v.chapters) && v.art != ssd_hd::CLOSE_UP)
                .filter_map(|v| {
                    let unit = v.when.strip_prefix("unit ")?.parse().ok()?;
                    Some((unit, v.art.as_str()))
                })
                .collect();
            // A unit the tables define that fights beside the party, or has art and no group, is no enemy
            cast.enemies.retain(|unit| !cast.party.contains(unit));
            let others: Vec<u8> = own
                .iter()
                .map(|&(unit, _)| unit)
                .filter(|unit| !cast.party.contains(unit) && !cast.enemies.contains(unit))
                .collect();
            cast.party.extend(others);

            let stand_ins: Vec<([u64; 3], Option<&str>)> = manifest
                .pose_stand_in
                .iter()
                .filter(|s| applies(&s.chapters))
                .filter_map(|s| Some((ssd_mod::pose::stand_in_keys(s)?, s.when.as_deref())))
                .collect();
            let sizes = OnceLock::new();
            let mut units = BTreeMap::new();
            let sides = cast
                .party
                .iter()
                .map(|&u| (u, "party"))
                .chain(cast.enemies.iter().map(|&u| (u, "enemy")));
            for (unit, side) in sides {
                let mut borrowed = unit;
                while let Some(&other) = like.get(&borrowed).filter(|&&other| other != borrowed) {
                    borrowed = other;
                }
                let Some(row) = decode::unit_row(view, borrowed) else { continue };
                let Some(colours) = decode::unit_palette(view, row) else { continue };
                let colours = colours.map(|c| {
                    [c, c >> 5, c >> 10].map(|x| {
                        let byte = ((x & 31) << 3) as u8;
                        byte | byte >> 5
                    })
                });
                // Super Saiyan Goku's poses have the pixels of Goku's: whose are drawn depends on the party
                let resolver = Resolver::new(&art.art, borrowed == 59, &sizes);
                let has_own = own.iter().any(|&(u, _)| u == unit);
                let mut found = Findings::default();
                for &pose in used.poses.keys() {
                    let pose = usize::from(pose);
                    if pose >= decode::pose_count(view, row.poseset) {
                        continue;
                    }
                    let Ok(decoded) = decode::decode_pose(view, row.poseset, pose) else {
                        continue;
                    };
                    let Some(shape) = decoded.shape.filter(|_| !decoded.short_tiles) else {
                        continue;
                    };
                    found.poses += 1;
                    let (key, mirror) = shape.keys();
                    let wanted = PoseRef { key, mirror: Some(mirror), field: false };
                    let exact = |wanted: &PoseRef| {
                        let owner = resolver.unit_for(wanted, &colours);
                        resolver.exact_art(wanted, &colours, owner.as_ref()).0
                    };
                    // As the renderer does: a stand-in for this unit, the pose's own art, the pose the pack names
                    // for a pose without art, then the art of the same shape
                    let named = |when: Option<&str>| {
                        stand_ins.iter().find_map(|&([of, draw, mirrored], condition)| {
                            let other = if of == key {
                                (draw, mirrored)
                            } else if of == mirror {
                                (mirrored, draw)
                            } else {
                                return None;
                            };
                            (condition == when).then_some(PoseRef {
                                key: other.0,
                                mirror: Some(other.1),
                                field: false,
                            })
                        })
                    };
                    let condition = format!("unit {unit}");
                    let at = named(Some(&condition))
                        .and_then(|other| exact(&other))
                        .or_else(|| exact(&wanted))
                        .or_else(|| named(None).and_then(|other| exact(&other)));
                    let at = at.or_else(|| resolver.shaped(&shape.arr, shape.w, shape.h, false));
                    let Some(at) = at else {
                        found.original.push(pose);
                        continue;
                    };
                    let object = art.art.objects()[at as usize].id.as_str();
                    let always = manifest
                        .pose_variant
                        .iter()
                        .any(|v| v.art == object && v.when == "always" && applies(&v.chapters));
                    if has_own && !always && !own.contains(&(unit, object)) {
                        found.borrowed.push(pose);
                    }
                }
                units.insert((unit, side), found);
            }
            report.insert(id.to_owned(), units);
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_variants_picture_is_the_box_grown_by_the_margin_on_each_side() {
        assert_eq!(super::variant_size((16, 24), 0), (64, 96));
        assert_eq!(super::variant_size((16, 24), 12), (88, 120));
    }
}
