//! Which `[[map]]` and `[[map_art]]` entries a `mod-map-art` run means: a pack's chapters may each have a map of one id
//! (`docs/mods/README.md`, "Chapter scope").

use anyhow::Context;
use ssd_mod::Pack;
use ssd_mod::{MapArtEntry, MapEntry};

/// Each `[[map_art]]` entry of map `id` with the map it draws: those of the session of `chapter`, or every one of the
/// pack without it (one, unless two chapters each have a map of that id).
///
/// # Errors
///
/// No entry of that map, or an entry whose map the pack does not have.
pub fn targets<'a>(
    pack: &'a Pack,
    id: u8,
    chapter: Option<&str>,
) -> anyhow::Result<Vec<(&'a MapArtEntry, &'a MapEntry)>> {
    let found: Vec<_> = pack
        .manifest
        .map_art
        .iter()
        .filter(|art| art.map == id)
        .filter(|art| chapter.is_none() || ssd_mod::applies(&art.chapters, chapter))
        .map(|art| {
            let map = match chapter {
                Some(_) => pack.session_map(id, chapter),
                None => pack.scoped_map(id, &art.chapters),
            };
            Ok((art, map.with_context(|| format!("the pack has no [[map]] {id}"))?))
        })
        .collect::<anyhow::Result<_>>()?;
    anyhow::ensure!(!found.is_empty(), "the pack has no [[map_art]] entry of map {id}");
    Ok(found)
}
