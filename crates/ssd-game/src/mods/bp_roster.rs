//! The wide BP's high part follows its fighter between the party and the places the story keeps records in: see
//! [`super::state`] for the layout and [`super::bp_copies`] for the other copies.
//!
//! A party record's high part is kept by slot. The story moves whole records out of the slots and others in: to the roster
//! (`$7E:2800`, by character) and back, to the two kept parties of the split-party scenes (`$7E:29A0`, `$7E:3A00`), up
//! over a member who leaves; and it builds new records in them. A character who is not in a slot keeps his high part in his
//! BP snapshot's part (`snapshot_high`), which these hooks write and read. Every hook declines when the block is not live
//! and resumes at its own key:
//! - `03:E42A`, a party record goes to the roster (every chapter set-up, save, gravity trial, split and leave does it
//!   first): the character's part takes the slot's;
//! - `03:E48F`, a roster record has come into a party slot (join, return, load, rebuilt party): the slot takes the
//!   character's part;
//! - `03:B203`, a new record is built in a slot: neither the slot nor the character keeps a part;
//! - `03:BD53` is the tables' hook, so the two temporary fighters of `03:BCB7` and `03:BCC9` and the record put back after
//!   them are handled at `03:BCED`: a record of a character with no snapshot gets none;
//! - `03:CFB9` (a member has left and those below moved up), `03:B8E5`, `03:E2A7` and `03:E39B` (a kept party has become
//!   the party): every slot takes its character's part;
//! - the enemy records the split-party scenes keep aside (`$7E:2B00`) keep their high parts at the block's
//!   [`ASIDE_AT`], with their own marker: written after each copy aside (`03:E2A1`, `03:E255`, and `03:BA52` for the first record alone), read
//!   after each copy back (`03:E395`, `03:E20D`, `03:D650`);
//! - `03:C5AE`: the effect that gives Piccolo a set BP by his level has written it: his slot keeps no part.

use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, ReturnKind, RoutineFn};

use super::state::{
    ASIDE_AT, ASIDE_MARK, ASIDE_MARKER_AT, BLOCK, ENEMY_SLOTS, MARKER, MARKER_AT, PARTY_SLOTS,
    enemy_record, party_record, record_high, snapshot_high,
};

/// `03:E42A`: the entry of the copy of a party record (`Y` its offset) to the roster.
pub(super) const TO_ROSTER_KEY: u32 = 0x03_E42A;
/// `03:E48F`: the `RTL` of the copy of a roster record to the party slot at offset `Y`.
pub(super) const FROM_ROSTER_KEY: u32 = 0x03_E48F;
/// `03:B203`: the entry of the builder of a new record (`X` the slot's offset, `$10` the character).
pub(super) const NEW_RECORD_KEY: u32 = 0x03_B203;
/// `03:BCED`: after the two temporary fighters are built and the record they displaced is back.
pub(super) const TEMPORARY_KEY: u32 = 0x03_BCED;
/// `03:CFB9`: the `RTL` of the removal of character `$164C` from the party.
pub(super) const REMOVED_KEY: u32 = 0x03_CFB9;
/// `03:B8E5`, `03:E2A7`, `03:E39B`: after a kept party has been copied over the party records.
pub(super) const KEPT_PARTY_KEYS: [u32; 3] = [0x03_B8E5, 0x03_E2A7, 0x03_E39B];
/// `03:C5AE`: after effect `$35` has stored Piccolo's BP.
pub(super) const SET_BP_KEY: u32 = 0x03_C5AE;

/// After each copy between the enemy records and the ones kept aside: the key, the records copied, and whether they went
/// aside (else they came back).
pub(super) const ASIDE_COPIES: [(u32, u32, bool); 6] = [
    (0x03_E2A1, ENEMY_SLOTS, true),
    (0x03_E255, ENEMY_SLOTS, true),
    (0x03_BA52, 1, true),
    (0x03_E395, ENEMY_SLOTS, false),
    (0x03_E20D, ENEMY_SLOTS, false),
    (0x03_D650, 1, false),
];

/// `$10`: the builder's character.
const BUILDER_CHARACTER: u16 = 0x10;
const RECORD_STRIDE: u32 = 0x20;
/// The record's flags: it is copied to the roster with either of bits 7 and 6.
const KEPT_FLAGS: u8 = 0xC0;
const ID_AT: u32 = 0x1C;

fn live(ctx: &mut Ctx<'_>) -> bool {
    MARKER.iter().enumerate().all(|(k, &byte)| ctx.read8(MARKER_AT + k as u32) == byte)
}

/// The slot of the record at `offset` from the party's first record.
fn slot_of(offset: u16) -> Option<u32> {
    let offset = u32::from(offset);
    (offset.is_multiple_of(RECORD_STRIDE) && offset / RECORD_STRIDE < PARTY_SLOTS)
        .then_some(offset / RECORD_STRIDE)
}

/// The bus address of the high part of party slot `slot`.
fn slot_part(slot: u32) -> Option<u32> {
    record_high(party_record(slot)).map(|at| BLOCK + at as u32)
}

/// The bus address of character `id`'s own high part.
fn own_part(id: u8) -> Option<u32> {
    snapshot_high(id).map(|at| BLOCK + at as u32)
}

/// The bus address of the high part of enemy slot `slot`.
fn enemy_part(slot: u32) -> Option<u32> {
    record_high(enemy_record(slot)).map(|at| BLOCK + at as u32)
}

/// The character of the record in `slot`, when it has one that the roster copy would keep.
fn character(ctx: &Ctx<'_>, slot: u32) -> Option<u8> {
    let record = party_record(slot);
    (ctx.peek8(record) & KEPT_FLAGS != 0).then(|| ctx.peek8(record + ID_AT))
}

/// Gives `slot` the high part of the character its record holds, or none.
fn fetch(ctx: &mut Ctx<'_>, slot: u32) {
    let Some(to) = slot_part(slot) else { return };
    let high = character(ctx, slot).and_then(own_part).map_or(0, |at| ctx.read16(at));
    ctx.write16(to, high);
}

/// [`TO_ROSTER_KEY`].
fn to_roster(ctx: &mut Ctx<'_>) {
    if live(ctx)
        && let Some(slot) = slot_of(ctx.y())
        && let Some(to) = character(ctx, slot).and_then(own_part)
        && let Some(from) = slot_part(slot)
    {
        let high = ctx.read16(from);
        ctx.write16(to, high);
    }
    ctx.resume_at(TO_ROSTER_KEY);
}

/// [`FROM_ROSTER_KEY`]. The roster record's flags may not mark it yet, so the slot is filled by its character alone.
fn from_roster(ctx: &mut Ctx<'_>) {
    if live(ctx)
        && let Some(slot) = slot_of(ctx.y())
        && let Some(to) = slot_part(slot)
    {
        let id = ctx.peek8(party_record(slot) + ID_AT);
        let high = own_part(id).map_or(0, |at| ctx.read16(at));
        ctx.write16(to, high);
    }
    ctx.resume_at(FROM_ROSTER_KEY);
}

/// [`NEW_RECORD_KEY`].
fn new_record(ctx: &mut Ctx<'_>) {
    if live(ctx)
        && let Some(slot) = slot_of(ctx.x())
    {
        let id = ctx.peek8(u32::from(ctx.d().wrapping_add(BUILDER_CHARACTER)));
        for at in [slot_part(slot), own_part(id)].into_iter().flatten() {
            ctx.write16(at, 0);
        }
    }
    ctx.resume_at(NEW_RECORD_KEY);
}

/// [`TEMPORARY_KEY`].
fn temporary(ctx: &mut Ctx<'_>) {
    if live(ctx) {
        for slot in 0..PARTY_SLOTS {
            let id = ctx.peek8(party_record(slot) + ID_AT);
            // 9 and 10 are the temporary fighters, built from their unit's row; past 11 there is no snapshot.
            if (matches!(id, 9 | 10) || own_part(id).is_none())
                && let Some(at) = slot_part(slot)
            {
                ctx.write16(at, 0);
            }
        }
    }
    ctx.resume_at(TEMPORARY_KEY);
}

/// Every slot takes its character's high part.
fn fetch_all(ctx: &mut Ctx<'_>, key: u32) {
    if live(ctx) {
        for slot in 0..PARTY_SLOTS {
            fetch(ctx, slot);
        }
    }
    ctx.resume_at(key);
}

fn removed(ctx: &mut Ctx<'_>) {
    fetch_all(ctx, REMOVED_KEY);
}

fn kept_party<const KEY: usize>(ctx: &mut Ctx<'_>) {
    fetch_all(ctx, KEPT_PARTY_KEYS[KEY]);
}

/// [`ASIDE_COPIES`]: the high parts go the way the records have just gone. With a neutral block the records have none:
/// going aside, a marker left by an earlier split is cleared; coming back, nothing is written.
fn aside_copy<const COPY: usize>(ctx: &mut Ctx<'_>) {
    let (key, records, aside) = ASIDE_COPIES[COPY];
    let marked = (0..4).all(|k| ctx.read8(ASIDE_MARKER_AT + k) == ASIDE_MARK[k as usize]);
    if live(ctx) {
        // The first marked copy starts from no parts: a copy of one record leaves the other slots with none.
        if aside && !marked {
            for slot in 0..ENEMY_SLOTS {
                ctx.write16(ASIDE_AT + 2 * slot, 0);
            }
            for (k, &byte) in ASIDE_MARK.iter().enumerate() {
                ctx.write8(ASIDE_MARKER_AT + k as u32, byte);
            }
        }
        for slot in 0..records {
            let Some(active) = enemy_part(slot) else { continue };
            let kept = ASIDE_AT + 2 * slot;
            if aside {
                let high = ctx.read16(active);
                ctx.write16(kept, high);
            } else {
                let high = if marked { ctx.read16(kept) } else { 0 };
                ctx.write16(active, high);
            }
        }
    } else if aside && marked {
        ctx.write8(ASIDE_MARKER_AT, 0);
    }
    ctx.resume_at(key);
}

/// [`SET_BP_KEY`]. The record keeps its own BP when the level is outside the table (`progression`), and its high part
/// with it.
fn set_bp(ctx: &mut Ctx<'_>) {
    if live(ctx)
        && !super::progression::keeps_piccolo_bp(ctx)
        && let Some(at) = slot_part(0)
    {
        ctx.write16(at, 0);
    }
    ctx.resume_at(SET_BP_KEY);
}

/// The hook entries, all `Patch`: they cost nothing and never call the original.
pub(super) fn hook_entries() -> Vec<HookEntry> {
    let patch = |name: &str, key: u32, func: RoutineFn| HookEntry {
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
    vec![
        patch("mod_bp_to_roster", TO_ROSTER_KEY, to_roster),
        patch("mod_bp_from_roster", FROM_ROSTER_KEY, from_roster),
        patch("mod_bp_new_record", NEW_RECORD_KEY, new_record),
        patch("mod_bp_temporary", TEMPORARY_KEY, temporary),
        patch("mod_bp_removed", REMOVED_KEY, removed),
        patch("mod_bp_kept_party_split", KEPT_PARTY_KEYS[0], kept_party::<0>),
        patch("mod_bp_kept_party_back", KEPT_PARTY_KEYS[1], kept_party::<1>),
        patch("mod_bp_kept_party_other", KEPT_PARTY_KEYS[2], kept_party::<2>),
        patch("mod_bp_set", SET_BP_KEY, set_bp),
        patch("mod_bp_aside_split", ASIDE_COPIES[0].0, aside_copy::<0>),
        patch("mod_bp_aside_party", ASIDE_COPIES[1].0, aside_copy::<1>),
        patch("mod_bp_aside_first", ASIDE_COPIES[2].0, aside_copy::<2>),
        patch("mod_bp_aside_back", ASIDE_COPIES[3].0, aside_copy::<3>),
        patch("mod_bp_aside_party_back", ASIDE_COPIES[4].0, aside_copy::<4>),
        patch("mod_bp_aside_first_back", ASIDE_COPIES[5].0, aside_copy::<5>),
    ]
}

/// The original's routines on the machine with the mods' hooks and no pack: each fighter's BP stays his.
#[cfg(test)]
mod real_rom {
    use super::*;
    use ssd_oracle::{Joypad, Machine, MemorySaveStore, NullAudio, StatusRegister, Stopped, Stops};

    const STUB: u32 = 0x7F_FE00;
    const BACK: u32 = STUB + 4;
    const ROSTER: u32 = 0x7E_2800;
    const MAP: u32 = 0x7E_01A0;
    const REMOVED_CHARACTER: u32 = 0x7E_164C;
    /// A byte of the record the builder leaves alone.
    const MARK_AT: u32 = 0x14;

    fn boot() -> Machine {
        let raw = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let rom = ssd_rom::normalize(&raw, None).unwrap().bytes;
        let crc = ssd_rom::crc32(&rom);
        let mut machine = Machine::with_image(
            rom,
            crc,
            Box::new(MemorySaveStore::default()),
            ssd_oracle::DEFAULT_WRAM_SEED,
        )
        .unwrap();
        let mut table = ssd_oracle::HookTable::new();
        crate::mods::install(&mut table);
        machine.set_hook_table(Some(table));
        let frame = Stops { frame_end: true, ..Stops::default() };
        for _ in 0..300 {
            machine.run(&frame, &mut |_| Joypad::default(), &mut NullAudio, 1).unwrap();
        }
        machine.write_wram(MARKER_AT, &MARKER).unwrap();
        machine.write_wram(BLOCK, &[0; 0x38]).unwrap();
        for slot in 0..PARTY_SLOTS {
            machine.write_wram(party_record(slot), &[0; 32]).unwrap();
        }
        machine
    }

    fn call(machine: &mut Machine, routine: u32, a: u16, x: u16, y: u16) {
        let [low, high, bank, _] = routine.to_le_bytes();
        machine.write_wram(STUB, &[0x22, low, high, bank]).unwrap();
        let mut registers = machine.cpu_registers();
        registers.pbr = (STUB >> 16) as u8;
        registers.pc = (STUB & 0xFFFF) as u16;
        registers.dbr = 0;
        registers.d = 0;
        registers.a = a;
        registers.x = x;
        registers.y = y;
        registers.p = StatusRegister::from(0x24);
        machine.set_cpu_registers(registers);
        machine.set_breakpoint(BACK);
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        for _ in 0..30 {
            match machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 2).unwrap() {
                Stopped::Breakpoint { key } if key == BACK => return,
                Stopped::FrameEnd => {}
                other => panic!("the routine did not return: {other:?}"),
            }
        }
        panic!("{routine:06X} did not return");
    }

    fn byte(machine: &Machine, address: u32) -> u8 {
        machine.wram()[(address - 0x7E_0000) as usize]
    }

    fn word(machine: &Machine, address: u32) -> u16 {
        u16::from_le_bytes([byte(machine, address), byte(machine, address + 1)])
    }

    /// A record of character `id` with a BP of `high << 24 | id`.
    fn record(id: u8) -> [u8; 32] {
        let mut record = [0; 32];
        record[0] = 0xC0;
        record[2] = 10;
        record[7] = id;
        record[ID_AT as usize] = id;
        record[MARK_AT as usize] = 0xA0 + id;
        record
    }

    /// The high part of character `id` in these tests.
    fn high_of(id: u8) -> u16 {
        100 + u16::from(id)
    }

    /// Puts the characters in the first slots, each with its high part in its slot.
    fn party(machine: &mut Machine, ids: &[u8]) {
        for (slot, &id) in ids.iter().enumerate() {
            let slot = slot as u32;
            machine.write_wram(party_record(slot), &record(id)).unwrap();
            machine.write_wram(slot_part(slot).unwrap(), &high_of(id).to_le_bytes()).unwrap();
        }
    }

    /// The characters of the slots in use and each slot's high part.
    fn highs(machine: &Machine) -> Vec<(u8, u16)> {
        (0..PARTY_SLOTS)
            .filter(|&slot| byte(machine, party_record(slot)) >= 0xC0)
            .map(|slot| {
                (byte(machine, party_record(slot) + ID_AT), word(machine, slot_part(slot).unwrap()))
            })
            .collect()
    }

    fn own(id: u8) -> (u8, u16) {
        (id, high_of(id))
    }

    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn a_fighter_who_goes_to_the_roster_and_comes_back_keeps_his_bp() {
        let mut machine = boot();
        party(&mut machine, &[0, 2]);
        // A save, a chapter's set-up and a gravity trial all copy the party to the roster first.
        call(&mut machine, 0x03_E419, 0, 0, 0);
        // The party is rebuilt in another order: Piccolo (2), then Goku (0), as a join or a load does.
        call(&mut machine, 0x03_EFFD, 0, 0, 0);
        call(&mut machine, 0x03_E461, 2, 0, 0);
        call(&mut machine, 0x03_E461, 0, 0, 0x20);
        assert_eq!(highs(&machine), [own(2), own(0)]);
    }

    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn a_fighter_who_never_had_a_wide_bp_takes_none_from_his_slot() {
        let mut machine = boot();
        party(&mut machine, &[0]);
        machine.write_wram(ROSTER + 32 * 3, &record(3)).unwrap();
        call(&mut machine, 0x03_E461, 3, 0, 0);
        assert_eq!(highs(&machine), [(3, 0)]);
    }

    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn a_new_record_has_no_high_part() {
        let mut machine = boot();
        party(&mut machine, &[0]);
        machine.write_wram(own_part(1).unwrap(), &[9, 0]).unwrap();
        // `$10` the character, `$11` the level, `X` the slot.
        machine.write_wram(0x7E_0010, &[1, 5]).unwrap();
        call(&mut machine, 0x03_B203, 0, 0, 0);
        assert_eq!(highs(&machine), [(1, 0)]);
        assert_eq!(word(&machine, own_part(1).unwrap()), 0);
    }

    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn the_members_below_one_who_leaves_keep_their_bp() {
        let mut machine = boot();
        party(&mut machine, &[0, 11, 2, 3]);
        machine.write_wram(0x7E_01BB, &[4]).unwrap();
        machine.write_wram(REMOVED_CHARACTER, &[11]).unwrap();
        call(&mut machine, 0x03_CF8C, 0, 0, 0);
        assert_eq!(highs(&machine), [own(0), own(2), own(3)]);
    }

    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn a_split_party_comes_back_with_its_bp() {
        let mut machine = boot();
        party(&mut machine, &[2, 3]);
        // The other team waits in `$7E:29A0`, its high parts with its characters.
        let mut other = [0_u8; 0x120];
        other[..32].copy_from_slice(&record(0));
        machine.write_wram(0x7E_29A0, &other).unwrap();
        machine.write_wram(own_part(0).unwrap(), &high_of(0).to_le_bytes()).unwrap();
        // `03:E351`: the party is kept in `$7E:3A00` and the other team takes its place.
        call(&mut machine, 0x03_E351, 0, 0, 0);
        assert_eq!(highs(&machine), [own(0)]);
        // `03:E26D`: and back.
        call(&mut machine, 0x03_E26D, 0, 0, 0);
        assert_eq!(highs(&machine), [own(2), own(3)]);
    }

    /// The save's party list leaves out a member who is knocked out, so those below him load a slot higher.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn a_save_and_a_load_keep_each_fighters_bp_past_one_knocked_out() {
        let mut machine = boot();
        party(&mut machine, &[0, 2, 3]);
        machine.write_wram(party_record(1), &[0x80]).unwrap();
        // The save: the list of the party, the records to the roster, and the sidecar's state.
        call(&mut machine, 0x03_E4D1, 0, 0, 0);
        call(&mut machine, 0x03_E419, 0, 0, 0);
        let saved = crate::mods::state::capture(machine.wram());
        // The load: the list's records from the roster, then the sidecar's state.
        call(&mut machine, 0x03_EFFD, 0, 0, 0);
        call(&mut machine, 0x03_E4F4, 0, 0, 0);
        ssd_oracle::apply_events(&mut machine, &crate::mods::state::apply_events(&saved)).unwrap();
        assert_eq!(highs(&machine), [own(0), own(3)]);
        assert_eq!(word(&machine, own_part(2).unwrap()), high_of(2), "he keeps it for later");
    }

    /// The high parts of the five enemy records.
    fn enemy_highs(machine: &Machine) -> [u16; 5] {
        std::array::from_fn(|slot| word(machine, enemy_part(slot as u32).unwrap()))
    }

    fn set_enemy_highs(machine: &mut Machine, highs: [u16; 5]) {
        for (slot, high) in highs.into_iter().enumerate() {
            machine.write_wram(enemy_part(slot as u32).unwrap(), &high.to_le_bytes()).unwrap();
        }
    }

    /// The two whole copies of the enemy records aside and back: `03:E26D` and `03:E351`, `03:E22E` and `03:E1EF`.
    /// Another battle's builder writes the slots in between, and a save and a load come between too.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn the_enemies_set_aside_come_back_with_their_bp() {
        for (aside, back) in [(0x03_E26D, 0x03_E351), (0x03_E22E, 0x03_E1EF)] {
            let mut machine = boot();
            party(&mut machine, &[0, 2]);
            set_enemy_highs(&mut machine, [1, 2, 3, 4, 5]);
            call(&mut machine, aside, 0, 0, 0);
            set_enemy_highs(&mut machine, [9; 5]);
            let saved = crate::mods::state::capture(machine.wram());
            // Another save's run left its own bytes.
            machine.write_wram(ASIDE_AT, &[7; 10]).unwrap();
            ssd_oracle::apply_events(&mut machine, &crate::mods::state::apply_events(&saved))
                .unwrap();
            call(&mut machine, back, 0, 0, 0);
            assert_eq!(enemy_highs(&machine), [1, 2, 3, 4, 5], "{aside:06X}, {back:06X}");
        }
    }

    /// The copies of the first enemy record alone: `03:BA44` aside, `03:D633` back (entered at its test of `$0C40`).
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn the_first_enemy_set_aside_alone_comes_back_with_its_bp() {
        let mut machine = boot();
        set_enemy_highs(&mut machine, [1, 2, 3, 4, 5]);
        call(&mut machine, 0x03_BA44, 0, 0, 0);
        set_enemy_highs(&mut machine, [9; 5]);
        machine.write_wram(0x7E_0C40, &[0]).unwrap();
        call(&mut machine, 0x03_D62E, 0, 0, 0);
        assert_eq!(enemy_highs(&machine), [1, 9, 9, 9, 9]);
    }

    /// Every map's chapter set-up, from a party whose members all have a wide BP: whoever is in the party after it has
    /// his own high part, or none for a record the set-up built anew.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn every_chapter_set_up_gives_each_fighter_his_own_bp() {
        for map in 0..32_u8 {
            let mut machine = boot();
            for id in 0..12_u8 {
                machine.write_wram(ROSTER + 32 * u32::from(id), &record(id)).unwrap();
                machine.write_wram(own_part(id).unwrap(), &high_of(id).to_le_bytes()).unwrap();
            }
            // Slots in an order no set-up uses, so a part that stays with its slot is seen.
            party(&mut machine, &[5, 6, 4, 7, 3, 1, 2, 0]);
            machine.write_wram(0x7E_01BB, &[8]).unwrap();
            machine.write_wram(0x7E_0190, &[5, 6, 4, 7, 3, 1, 2, 0, 0xFF]).unwrap();
            machine.write_wram(0x7E_29A0, &[0xFF; 0x20]).unwrap();
            machine.write_wram(0x7E_2AA0, &[0xFF; 0x20]).unwrap();
            machine.write_wram(MAP, &[map]).unwrap();
            call(&mut machine, 0x03_EA1E, 0, 0, 0);
            for (id, high) in highs(&machine) {
                let record = (0..PARTY_SLOTS)
                    .map(party_record)
                    .find(|&at| byte(&machine, at + ID_AT) == id)
                    .unwrap();
                // The records of these tests carry a mark the builder of a new record does not write. (A guest the
                // set-up brings has an id past the roster's, $63 on Namek's maps: the sum is not a byte's.)
                let kept = u16::from(byte(&machine, record + MARK_AT)) == 0xA0 + u16::from(id);
                assert_eq!(
                    high,
                    if kept { high_of(id) } else { 0 },
                    "map {map}: character {id} (kept: {kept})"
                );
            }
        }
    }
}
