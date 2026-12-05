//! Zarbon's fight (group `$38`, his change of form, group `$39`) with wide BPs, on the machine with the mods' hooks and no
//! pack: every high part of the mod state block stays what it should be to the end of the fight, and a high part an earlier
//! battle left in an enemy slot does not reach the enemies built next.
//!
//! Needs the game's ROM and the reference replay `secret-zarbon-vegeta-joins` in `.work/replays`:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test zarbon_wide_bp_real_rom -- --ignored --nocapture`.

use ssd_game::mods::state::{
    self, BLOCK, ENEMY_HIGH, ENEMY_SLOTS, PARTY_SLOTS, SIDE_HIGH, SNAPSHOT_HIGH,
};
use ssd_menus::mods_state::{HIGH_BYTES, ModState};
use ssd_oracle::{HookTable, Joypad, Machine, NullAudio, Replay, Stops, apply_events};

const GROUP: usize = 0x0EA3;
const MODE: usize = 0x24;
const PARTY: usize = 0x0B00;
const ENEMIES: usize = 0x0E00;
const ZARBON: u8 = 0x1E;
const CHANGED: u8 = 0x1F;
/// A frame on the map before the fight is armed, and the most frames the fight is given.
const APPLY_AT: u64 = 2_700;
const LIMIT: u64 = 40_000;

/// The high part character `id` carries: a different one for each.
fn high_of(id: u8) -> u16 {
    u16::from(id) % 3 + 1
}

fn word(wram: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([wram[at], wram[at + 1]])
}

fn block_word(wram: &[u8], offset: usize) -> u16 {
    word(wram, (BLOCK - 0x7E_0000) as usize + offset)
}

/// The party's present members: slot and character id.
fn members(wram: &[u8]) -> Vec<(usize, u8)> {
    (0..PARTY_SLOTS as usize)
        .filter(|slot| wram[PARTY + 32 * slot] >= 0xC0)
        .map(|slot| (slot, wram[PARTY + 32 * slot + 0x1C]))
        .collect()
}

fn poke(machine: &mut Machine, at: usize, value: u16) {
    machine.write_wram(0x7E_0000 + at as u32, &value.to_le_bytes()).unwrap();
}

#[test]
#[ignore = "needs SSD_ROM_PATH and .work/replays"]
fn zarbons_change_of_form_keeps_every_wide_bp() {
    let raw = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
    let rom = ssd_rom::normalize(&raw, None).unwrap().bytes;
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../.work/replays/secret-zarbon-vegeta-joins.ssdreplay"
    );
    let replay = Replay::from_bytes(
        &std::fs::read(path).expect("the reference replay"),
        ssd_rom::crc32(&rom),
        ssd_oracle::CORE_VERSION,
    )
    .expect("a replay of this ROM and core");
    let mut machine = replay.power_on(rom).unwrap();
    // After the recording ends, A is pressed on and off: it reads the messages and takes the first command.
    let input = |frame: u64| {
        if frame < replay.frames() {
            replay.input(frame)
        } else {
            Joypad { a: frame % 6 < 2, ..Joypad::default() }
        }
    };
    let stops = Stops { frame_end: true, ..Stops::default() };
    let step = |machine: &mut Machine| {
        machine.run(&stops, &mut |f| input(f), &mut NullAudio, u64::MAX).unwrap();
    };
    while machine.frame_count() < APPLY_AT {
        step(&mut machine);
    }
    let mut table = HookTable::new();
    ssd_game::mods::install(&mut table);
    machine.set_hook_table(Some(table));

    // The state of a save with wide BPs: the members' high parts by slot and by character, and, in the enemy and side
    // slots, what an earlier battle with a wide enemy left there.
    let mut high = vec![0_u8; HIGH_BYTES];
    let mut put = |offset: usize, value: u16| {
        high[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    };
    let before = members(machine.wram());
    assert!(!before.is_empty(), "a party");
    for &(slot, id) in &before {
        put(state::PARTY_HIGH + 2 * slot, high_of(id));
        put(SNAPSHOT_HIGH + 2 * usize::from(id), high_of(id));
    }
    for slot in 0..ENEMY_SLOTS as usize {
        put(ENEMY_HIGH + 2 * slot, 0x1234);
    }
    put(SIDE_HIGH, 0x1234);
    put(SIDE_HIGH + 2, 0x1234);
    let saved = ModState { high: Some(high), ..ModState::default() };
    apply_events(&mut machine, &state::apply_events(&saved)).unwrap();

    let ids: Vec<u8> = before.iter().map(|&(_, id)| id).collect();
    let (mut first_form, mut changed, mut ended) = (false, false, false);
    while machine.frame_count() < LIMIT && !ended {
        step(&mut machine);
        let frame = machine.frame_count();
        let wram = machine.wram();
        let (group, unit, mode) = (wram[GROUP], wram[ENEMIES + 1], wram[MODE] & 0x7F);
        let built = wram[ENEMIES] != 0 && word(wram, ENEMIES + 3) != 0;
        for (slot, id) in members(wram) {
            if ids.contains(&id) {
                assert_eq!(
                    block_word(wram, state::PARTY_HIGH + 2 * slot),
                    high_of(id),
                    "frame {frame}: the high part of character {id} in slot {slot}"
                );
            }
        }
        for &id in &ids {
            assert_eq!(
                block_word(wram, SNAPSHOT_HIGH + 2 * usize::from(id)),
                high_of(id),
                "frame {frame}: the snapshot's high part of character {id}"
            );
        }
        let new_form = (group == 0x38 && unit == ZARBON && !first_form)
            || (group == 0x39 && unit == CHANGED && !changed);
        if built && new_form && matches!(mode, 2 | 4) {
            for slot in 0..ENEMY_SLOTS as usize {
                assert_eq!(
                    block_word(wram, ENEMY_HIGH + 2 * slot),
                    0,
                    "frame {frame}: enemy slot {slot} keeps no earlier battle's high part"
                );
            }
            first_form |= unit == ZARBON;
            changed |= unit == CHANGED;
            // His BP goes wide as the party's, so that a hit is of the original's size and the form changes.
            poke(&mut machine, (BLOCK - 0x7E_0000) as usize + ENEMY_HIGH, 2);
        }
        // The first form is held just above its floor, the second at its last point, once its build has been seen.
        let wram = machine.wram();
        let hp = word(wram, ENEMIES + 3);
        if matches!(wram[MODE] & 0x7F, 2 | 4) && frame.is_multiple_of(60) {
            if first_form && !changed && unit == ZARBON && hp > 34 {
                poke(&mut machine, ENEMIES + 3, 34);
                poke(&mut machine, 0x1443, 34);
            }
            if changed && hp > 1 {
                poke(&mut machine, ENEMIES + 3, 1);
                poke(&mut machine, 0x1443, 1);
            }
        }
        ended = changed && machine.wram()[MODE] & 0x7F == 0;
    }
    assert!(first_form, "Zarbon's first form fought");
    assert!(changed, "Zarbon changed form");
    assert!(ended, "the fight ended on the map");
}
