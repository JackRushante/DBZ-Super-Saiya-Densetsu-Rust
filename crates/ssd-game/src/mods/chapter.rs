//! The chapter wrappers of the packs (M10, Task 8): the way past the title in a chapter's session, and the ending that
//! completes the game.
//!
//! **The title.** In a chapter's session (the image has [`Family::ChapterStart`]) the title is not shown: its choice of
//! GAME START would start the main story, and a save made there writes over the chapter's. The wrapper at the title
//! routine ([`TITLE_KEY`], `00:9D97`, which the boot calls) does what the title and Continue do (`docs/re/data/
//! title-chapters.md`, section 3):
//! - with one save in the cartridge, it loads it as the Yes of "Load game?" does (`03:E5FC` and the travel mode of a
//!   party in the air) and leaves the boot the mode that loads the map;
//! - with two or three, it returns Continue: the original's "Which slot?" asks, so a save made in another slot is
//!   never passed over;
//! - with none, and in the main story, it declines: the title runs.
//!
//! Every way back to the title goes through the boot (a Game Over, a reset, a chapter's end), so each leads back into
//! the chapter's save. Only the host leaves the chapter ("Main game" on the Data packs screen).
//!
//! **The ending.** The ending runs one of two mode inits,
//! `00:96A5` (mode `$11`) and `00:9730` (mode `$12`), once per ending (`docs/re/data/title-chapters.md`, section 7). Each wrapper
//! sets a four-byte marker of the mod state block (`$7F:FB38`, free in [`super::state`]) and declines, so the original init runs as it
//! would. The menu driver reads the marker in every frame and reports it as the application event [`COMPLETED_TAG`] (see
//! [`completion_events`]); the app writes the `completed` file of the saves folder, and `ssd_mod::chapter::unlocked` reads the
//! file. All the wrappers are installed with the other redirectors, so they run in Enhanced runs only.

use super::redirect::overlay;
use ssd_mod::Family;
use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, HostEvent, ReturnKind};

/// The title routine (`00:9D97`: the intro, the title screen and its menu), which the boot calls; it returns with `RTS`
/// the player's choice in A, [`CONTINUE`] for Continue.
pub const TITLE_KEY: u32 = 0x00_9D97;
const CONTINUE: u8 = 0xFF;
/// The slot loader (`03:E5FC`, `RTL`): copies the save slot named by [`LOAD_SLOT`] into work RAM and builds the party.
const LOAD: u32 = 0x03_E5FC;
pub(crate) const LOAD_SLOT: u32 = 0x7E_0D8E;
/// `game_mode`, and the value that makes the main loop run mode 0's init, the ordinary map load.
const GAME_MODE: u32 = 0x7E_0024;
const LOAD_THE_MAP: u8 = 0x80;
/// The saved flight bits, and the two words of the travel mode a Continue sets for a party in the air.
const FLIGHT: u32 = 0x7E_01BC;
const TRAVEL: [u32; 2] = [0x7E_0D55, 0x7E_0D57];
/// The battery save on the bus.
const SRAM: u32 = 0x70_0000;

/// The application event of a completed game. Its payload is empty: the event is the fact. The next free tag after
/// `state::MODS_TAG` (4).
pub const COMPLETED_TAG: u8 = 5;
/// The entries of the two endings' mode inits: the wrappers' keys.
pub const ENDING_11: u32 = 0x00_96A5;
pub const ENDING_12: u32 = 0x00_9730;
/// The marker: the four bytes `SSDc` at [`MARKER_AT`], written by an ending's init and cleared when the driver reports it. Four bytes,
/// because the power-on fill of work RAM is random (see `state`): one byte of it can be any value.
pub const MARKER_AT: u32 = 0x7F_FB38;
/// The four bytes of the marker.
pub const MARKER: [u8; 4] = *b"SSDc";

/// The application event of a chapter's end (`chapter.end`, `super::scene_ext`). Its payload is empty: the chapter is
/// the one the run plays.
pub const CHAPTER_END_TAG: u8 = 6;

/// The application event of a chapter completed with the party left on the field (`chapter.complete`): the same records as
/// [`CHAPTER_END_TAG`]'s, but no boot follows. Its marker is `SSDj` at [`END_MARKER_AT`].
pub const CHAPTER_ROAM_TAG: u8 = 7;
const ROAM_MARKER: [u8; 4] = *b"SSDj";
/// The marker of a chapter's end: the four bytes `SSDh` at [`END_MARKER_AT`], in the mod state block (free in
/// [`super::state`]), cleared when the driver reports it.
pub const END_MARKER_AT: u32 = 0x7F_FB3C;
/// The four bytes of that marker.
pub const END_MARKER: [u8; 4] = *b"SSDh";

/// The marker `SSDk` at [`END_HELD_AT`] says that `chapter.end` has marked the end and waits a frame, so that the driver
/// reports it and the application makes the end save from a work RAM the boot has not cleared yet.
pub const END_HELD_AT: u32 = 0x7F_FBA0;
const END_HELD: [u8; 4] = *b"SSDk";

/// Whether `chapter.end` is holding for the end's report; sets or clears the hold as `hold` says.
pub(super) fn end_held(bus: &mut impl super::scene_ext::Bus, hold: bool) -> bool {
    let held = (0..4).all(|k| bus.read(END_HELD_AT + k) == END_HELD[k as usize]);
    for (offset, byte) in END_HELD.into_iter().enumerate() {
        bus.write(END_HELD_AT + offset as u32, if hold { byte } else { 0 });
    }
    held
}

/// Writes the marker of a chapter's end.
pub(super) fn mark_end(bus: &mut impl super::scene_ext::Bus) {
    for (offset, byte) in END_MARKER.into_iter().enumerate() {
        bus.write(END_MARKER_AT + offset as u32, byte);
    }
}

/// The index of the marker in work RAM (the first byte of work RAM, `$7E:0000`, is index 0).
#[cfg(test)]
fn marker_index() -> usize {
    (MARKER_AT - 0x7E_0000) as usize
}

/// The host events of a frame for the marker `marker` at `address`: when it is there, its clear (a write of the block)
/// and the event `tag`. The clear keeps the event to one frame, and a replay carries both.
fn marker_events(wram: &[u8], address: u32, marker: [u8; 4], tag: u8) -> Vec<HostEvent> {
    let at = (address - 0x7E_0000) as usize;
    if wram.get(at..at + marker.len()) != Some(&marker[..]) {
        return Vec::new();
    }
    vec![
        HostEvent::Wram { address, bytes: vec![0; marker.len()] },
        HostEvent::App { tag, payload: Vec::new() },
    ]
}

/// The hook entries of the wrappers: Patch mode, costing nothing of their own (as the other redirectors).
#[must_use]
pub fn hook_entries() -> Vec<HookEntry> {
    let entry = |name: &str, key: u32, func: ssd_oracle::RoutineFn| HookEntry {
        name: name.to_owned(),
        key,
        mode: HookMode::Patch,
        action: HookAction::Routine { func, ret: ReturnKind::Rtl },
        entry_m8: None,
        entry_x8: None,
        flags_mask: 0,
        verify_sample: 1,
        cycles: Some(0),
        bound: None,
        budget_frames: None,
    };
    let mut title = entry("mod_chapter_title", TITLE_KEY, title_wrapper);
    title.action = HookAction::Routine { func: title_wrapper, ret: ReturnKind::Rts };
    title.entry_m8 = Some(true);
    vec![
        entry("mod_completed_11", ENDING_11, ending_11),
        entry("mod_completed_12", ENDING_12, ending_12),
        title,
    ]
}

/// The title (see the module documentation).
fn title_wrapper(ctx: &mut Ctx<'_>) {
    if overlay(ctx, Family::ChapterStart, 0).is_none() {
        ctx.resume_at(TITLE_KEY);
        return;
    }
    // The boot has checked the slots by now (`03:E70E`): a slot with the mark is a good one.
    let used: Vec<u8> = (0_u8..)
        .zip(ssd_save::SLOT_BASES)
        .filter(|&(_, base)| {
            let mark = SRAM + (base + ssd_save::MARK_OFFSET) as u32;
            (mark..).zip(ssd_save::MARK).all(|(address, byte)| ctx.read8(address) == byte)
        })
        .map(|(slot, _)| slot)
        .collect();
    match used[..] {
        [] => ctx.resume_at(TITLE_KEY),
        [slot] => load(ctx, slot),
        _ => ctx.set_al(CONTINUE),
    }
}

/// Loads save slot `slot` as the Yes of the original's "Load game?" does, and returns to the boot as a new game does:
/// with the mode set, and not Continue in A.
fn load(ctx: &mut Ctx<'_>, slot: u8) {
    ctx.write8(LOAD_SLOT, slot);
    // An error stays with the context: the dispatch returns it.
    if ctx.call_original(LOAD, ReturnKind::Rtl).is_err() {
        return;
    }
    let flight = ctx.read8(FLIGHT);
    if flight & 0x01 != 0 {
        ctx.write8(FLIGHT, flight | 0x20);
        let travel = if flight & 0x40 != 0 { 4 } else { 2 };
        for address in TRAVEL {
            ctx.write8(address, travel);
            ctx.write8(address + 1, 0);
        }
    }
    ctx.write8(GAME_MODE, LOAD_THE_MAP);
    ctx.set_al(0);
}

/// Mode `$11`'s init: marks the game completed, then the original init runs.
fn ending_11(ctx: &mut Ctx<'_>) {
    for (offset, byte) in MARKER.into_iter().enumerate() {
        ctx.write8(MARKER_AT + offset as u32, byte);
    }
    ctx.resume_at(ENDING_11);
}

/// Mode `$12`'s init: marks the game completed, then the original init runs.
fn ending_12(ctx: &mut Ctx<'_>) {
    for (offset, byte) in MARKER.into_iter().enumerate() {
        ctx.write8(MARKER_AT + offset as u32, byte);
    }
    ctx.resume_at(ENDING_12);
}

/// The host events of a frame for the completion of the game: the event [`COMPLETED_TAG`] once its marker is set.
#[must_use]
pub fn completion_events(wram: &[u8]) -> Vec<HostEvent> {
    marker_events(wram, MARKER_AT, MARKER, COMPLETED_TAG)
}

/// The same for a chapter's end: the event [`CHAPTER_END_TAG`], or [`CHAPTER_ROAM_TAG`] when the party stays on the field.
#[must_use]
pub fn chapter_end_events(wram: &[u8]) -> Vec<HostEvent> {
    let mut events = marker_events(wram, END_MARKER_AT, END_MARKER, CHAPTER_END_TAG);
    events.extend(marker_events(wram, END_MARKER_AT, ROAM_MARKER, CHAPTER_ROAM_TAG));
    events
}

/// Writes the marker of `chapter.complete`.
pub(super) fn mark_roam(bus: &mut impl super::scene_ext::Bus) {
    for (offset, byte) in ROAM_MARKER.into_iter().enumerate() {
        bus.write(END_MARKER_AT + offset as u32, byte);
    }
}

/// The party records in work RAM (nine of 32 bytes), the image (`$7E:2800`) and the page (`$0100`) a save slot is made of.
const PARTY_RECORDS: usize = 0x0B00;
const IMAGE_AT: usize = 0x2800;
const PAGE_AT: usize = 0x0100;
/// Where the leader's position is on the page, and where the save routine copies it for the load.
const LEADER_LIVE: usize = 0xA2;
const LEADER_SAVED: usize = 0xAA;

/// A chapter's end save: the party as it stands when the chapter ends, in the format of a save slot, and the mod state
/// beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndSave {
    /// A battery save (`ssd.sav`'s format) with the party as its slot 1.
    pub sram: Vec<u8>,
    /// The sidecar (`ssd.mods`'s format) of that slot: the wide BP, the wide levels and the extended flags; `None` when the
    /// run has none of them.
    pub mods: Option<Vec<u8>>,
}

/// The save the game's save routine (`03:E556`) would make of `wram` now (`docs/re/data/save-format.md`): the image and the
/// page as they are, each party record copied to its character's place in the image, the party's list, the leader's
/// position copied for the load, then the mark, the checksum and the backup copy of [`ssd_save::SaveFile::set_slot`]. The
/// mod state ([`super::state::capture_listed`]) is keyed to its checksum. A member who is down is in this party (the game's
/// own list leaves him out). `None` when no party record is live.
#[must_use]
pub fn end_save(wram: &[u8]) -> Option<EndSave> {
    use ssd_menus::mods_state::ModsSidecar;
    let image = wram.get(IMAGE_AT..IMAGE_AT + ssd_save::IMAGE_LEN)?;
    let page = wram.get(PAGE_AT..PAGE_AT + ssd_save::PAGE_LEN)?;
    let mut slot = ssd_save::Slot::empty();
    for (at, &byte) in image.iter().enumerate().take(ssd_save::MARK_OFFSET) {
        slot.set_image_byte(at, byte);
    }
    for (at, &byte) in page.iter().enumerate().take(ssd_save::PAGE_LEN - 2) {
        slot.set_page_byte(at, byte);
    }
    let (mut party, mut listed) = (Vec::new(), Vec::new());
    for member in 0..ssd_save::PARTY_MAX {
        let at = PARTY_RECORDS + member * ssd_save::RECORD_LEN;
        let record = wram.get(at..at + ssd_save::RECORD_LEN)?;
        let id = record[0x1C];
        if record[0] & 0xC0 == 0 || usize::from(id) >= ssd_save::ROSTER_LEN || party.contains(&id) {
            continue;
        }
        let mut copy = ssd_save::Record::blank();
        copy.0.copy_from_slice(record);
        slot.set_record(id, &copy).ok()?;
        party.push(id);
        listed.push(member as u32);
    }
    if party.is_empty() {
        return None;
    }
    slot.set_party(&party).ok()?;
    for k in 0..4 {
        slot.set_page_byte(LEADER_SAVED + k, page[LEADER_LIVE + k]);
    }
    let mut file = ssd_save::SaveFile::blank();
    file.set_slot(0, &slot).ok()?;
    let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
    let sum = u16::from_le_bytes([file.as_bytes()[at], file.as_bytes()[at + 1]]);
    let state = super::state::capture_listed(wram, &listed);
    let mods = (!state.is_empty()).then(|| {
        let mut sidecar = ModsSidecar::empty();
        sidecar.store(0, sum, state);
        sidecar.to_bytes()
    });
    Some(EndSave { sram: file.as_bytes().to_vec(), mods })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_endings_and_the_title_are_patch_entries_that_cost_nothing_and_carry_no_cheat_key() {
        let entries = hook_entries();
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["mod_completed_11", "mod_completed_12", "mod_chapter_title"]);
        for entry in &entries {
            assert_eq!(entry.mode, HookMode::Patch, "{}", entry.name);
            assert_eq!(entry.cycles, Some(0), "{}", entry.name);
            assert!(matches!(entry.action, HookAction::Routine { .. }), "{}", entry.name);
            assert!(
                crate::cheats::hook_entries().iter().all(|cheat| cheat.key != entry.key),
                "{}: a cheat key",
                entry.name
            );
        }
        assert_eq!(entries[0].key, ENDING_11);
        assert_eq!(entries[1].key, ENDING_12);
        assert_eq!(entries[2].key, TITLE_KEY);
        assert!(matches!(entries[2].action, HookAction::Routine { ret: ReturnKind::Rts, .. }));
    }

    #[test]
    fn a_chapters_end_is_reported_once_and_is_not_the_games_completion() {
        let mut wram = vec![0_u8; 0x2_0000];
        assert!(chapter_end_events(&wram).is_empty(), "no marker, no event");
        let at = (END_MARKER_AT - 0x7E_0000) as usize;
        wram[at..at + END_MARKER.len()].copy_from_slice(&END_MARKER);
        assert_eq!(completion_events(&wram), Vec::new());
        assert_eq!(
            chapter_end_events(&wram),
            [
                HostEvent::Wram { address: END_MARKER_AT, bytes: vec![0; 4] },
                HostEvent::App { tag: CHAPTER_END_TAG, payload: Vec::new() },
            ]
        );
        assert_eq!(CHAPTER_END_TAG, 6, "the next free tag after the completion's (5)");
    }

    #[test]
    fn a_marked_frame_reports_the_completion_once_and_clears_the_marker() {
        let mut wram = vec![0_u8; 0x2_0000];
        assert!(completion_events(&wram).is_empty(), "no marker, no event");
        wram[marker_index()..marker_index() + MARKER.len()].copy_from_slice(&MARKER);
        let events = completion_events(&wram);
        assert_eq!(
            events,
            [
                HostEvent::Wram { address: MARKER_AT, bytes: vec![0; MARKER.len()] },
                HostEvent::App { tag: COMPLETED_TAG, payload: Vec::new() },
            ]
        );
        assert_eq!(COMPLETED_TAG, 5, "the next free tag after the mod state's (4)");
    }

    /// Work RAM with two party members (Goku, id 0, and Vegeta, id 3), a page and a leader's position.
    fn party_wram() -> Vec<u8> {
        let mut wram = vec![0_u8; 0x2_0000];
        for (member, id, level) in [(0_usize, 0_u8, 61_u8), (1, 3, 62)] {
            let at = PARTY_RECORDS + member * 32;
            wram[at] = 0xC0;
            wram[at + 2] = level;
            wram[at + 0x1C] = id;
        }
        // A record of the image that is not in the party, and an item and the leader's place on the page.
        wram[IMAGE_AT + 32 * 5 + 2] = 9;
        wram[PAGE_AT] = 7;
        wram[PAGE_AT + LEADER_LIVE..PAGE_AT + LEADER_LIVE + 4].copy_from_slice(&[1, 2, 3, 4]);
        wram
    }

    #[test]
    fn an_end_save_is_a_good_slot_of_the_party_as_it_stands() {
        let save = end_save(&party_wram()).expect("a party");
        let file = ssd_save::SaveFile::from_bytes(&save.sram).unwrap();
        assert_eq!(file.status(0).unwrap(), ssd_save::SlotStatus::Good);
        let slot = file.slot(0).unwrap();
        assert_eq!(slot.party(), [0, 3], "the party's list, in order");
        assert_eq!(slot.record(0).unwrap().level(), 61);
        assert_eq!(slot.record(3).unwrap().level(), 62, "a record goes to its character's place");
        assert_eq!(slot.record(5).unwrap().level(), 9, "the others stay as they were");
        assert_eq!(slot.page()[0], 7);
        assert_eq!((slot.leader().x, slot.leader().y), (0x0201, 0x0403), "saved for the load");
        assert_eq!(save.mods, None, "no mod state in this run");
        for other in [1, 2] {
            assert_ne!(file.status(other).unwrap(), ssd_save::SlotStatus::Good, "slot {other}");
        }
    }

    #[test]
    fn an_end_save_keeps_the_mod_state_under_the_slots_checksum() {
        let mut wram = party_wram();
        let at = (super::super::state::MARKER_AT - 0x7E_0000) as usize;
        wram[at..at + 4].copy_from_slice(&super::super::state::MARKER);
        let high = (super::super::state::BLOCK - 0x7E_0000) as usize;
        wram[high] = 5;
        let save = end_save(&wram).unwrap();
        let sidecar =
            ssd_menus::mods_state::ModsSidecar::from_bytes(&save.mods.expect("a sidecar")).unwrap();
        let sum_at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
        let sum = u16::from_le_bytes([save.sram[sum_at], save.sram[sum_at + 1]]);
        assert_eq!(sidecar.entry_for(0, sum).unwrap().high.as_ref().unwrap()[0], 5);
    }

    #[test]
    fn an_end_save_keeps_each_members_wide_bp_when_one_is_knocked_out() {
        use super::super::state::{BLOCK, MARKER, MARKER_AT, PARTY_HIGH};
        let mut wram = party_wram();
        let mut put = |at: usize, bytes: &[u8]| wram[at..at + bytes.len()].copy_from_slice(bytes);
        for (member, (flags, id, high)) in
            [(0x80, 1, 10_u16), (0xC0, 2, 20)].into_iter().enumerate()
        {
            let record = PARTY_RECORDS + member * ssd_save::RECORD_LEN;
            put(record, &[flags]);
            put(record + 0x1C, &[id]);
            let block = (BLOCK - 0x7E_0000) as usize + PARTY_HIGH;
            put(block + 2 * member, &high.to_le_bytes());
        }
        put((MARKER_AT - 0x7E_0000) as usize, &MARKER);
        let save = end_save(&wram).unwrap();
        let slot = ssd_save::SaveFile::from_bytes(&save.sram).unwrap().slot(0).unwrap();
        assert_eq!(slot.party(), [1, 2], "the one who is down is in the party of the end");
        let mods = ssd_menus::mods_state::ModsSidecar::from_bytes(&save.mods.unwrap()).unwrap();
        let high = mods.saves[0].state.high.as_ref().unwrap();
        assert_eq!(high[PARTY_HIGH..PARTY_HIGH + 4], [10, 0, 20, 0], "each has his own");
    }

    #[test]
    fn no_party_no_end_save() {
        assert_eq!(end_save(&vec![0_u8; 0x2_0000]), None);
        assert_eq!(end_save(&[]), None, "a short memory");
    }
}
