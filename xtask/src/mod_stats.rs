//! `mod-check --stats`: what each session of a set of data packs uses of what an image holds (`ssd_mod::stats`).

use ssd_mod::{Pack, PackError, text};

/// The ids of the chapters `packs` offer, in the order of the packs and of their files.
fn chapters(packs: &[Pack]) -> Result<Vec<String>, PackError> {
    let mut ids = Vec::new();
    for pack in packs {
        for entry in &pack.manifest.chapters {
            ids.extend(pack.chapters(entry)?.unwrap_or_default().into_iter().map(|one| one.id));
        }
    }
    Ok(ids)
}

/// Prints one row a session: the main story, then each chapter. A session that does not build says why.
pub fn print(rom: &[u8], packs: &[Pack]) -> anyhow::Result<()> {
    println!(
        "{:<16} {:>11} {:>13} {:>13} {:>8} {:>5} {:>5} {:>6} {:>4} {:>6}",
        "session",
        "entries",
        "dialogue",
        "narration",
        "triggers",
        "doors",
        "shops",
        "scenes",
        "maps",
        "image"
    );
    // The strings a table takes from the packs: from its first free index to the highest.
    let room = |first: u16| usize::from(text::MAX_INDEX - first) + 1;
    let sessions = std::iter::once(None).chain(chapters(packs)?.into_iter().map(Some));
    for session in sessions {
        let name = session.as_deref().unwrap_or("(main story)");
        match ssd_mod::stats(rom, packs, session.as_deref()) {
            Ok(found) => println!(
                "{name:<16} {:>11} {:>13} {:>13} {:>8} {:>5} {:>5} {:>6} {:>4} {:>4} M",
                format!("{}/{}", found.entries, found.entries_max),
                format!("{}/{}", found.dialogue, room(text::FIRST_DIALOGUE)),
                format!("{}/{}", found.narration, room(text::FIRST_NARRATION)),
                format!("{}/{}", found.triggers, ssd_mod::trigger::MAX_TRIGGERS),
                found.doors,
                found.shops,
                found.scenes,
                found.maps,
                found.image_len >> 20
            ),
            Err(error) => println!("{name:<16} {error}"),
        }
    }
    Ok(())
}
