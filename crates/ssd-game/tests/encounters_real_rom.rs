//! The random battles of the field in Classic and in Remastered: the stop at a level on maps 0 and 2 (`02:D477`), and the
//! battles queued after one met in fast flight (`02:D262`). The game's own routines run, called on staged work RAM.
//!
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test encounters_real_rom -- --ignored`

use ssd_menus::cheats::Cheats;
use ssd_oracle::{
    HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio, StatusRegister, Stopped,
    Stops,
};

const BOOT_FRAMES: u64 = 120;
/// Where the test writes its `JSL`, and the address after it.
const CALL: u32 = 0x7F_FE00;
const BACK: u32 = CALL + 4;
const PARTY: u32 = 0x7E_0B00;
const MAP_ID: u32 = 0x7E_01A0;
const LEVEL: u32 = 0x7E_0D8A;
const ZONE: u32 = 0x7E_0D8B;
/// The encounter timer, the flight bits (bit 0 in the air, bit 6 fast), the queue, and the random byte the queue is drawn with.
const TIMER: u32 = 0x7E_00AA;
const FLIGHT: u32 = 0x7E_01BC;
const QUEUE: u32 = 0x7E_01BF;
const RANDOM: u32 = 0x7E_002F;
/// The leader's position in blocks of 256 pixels (the high bytes the zones are looked up with).
const LEADER: [u32; 2] = [0x7E_0034, 0x7E_0036];
const GOKU: u8 = 0;
const PICCOLO: u8 = 2;

struct Rig {
    machine: Machine,
    remastered: bool,
}

impl Rig {
    fn new(remastered: bool) -> Self {
        let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
        let rom = ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap();
        assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
        let mut machine = Machine::new(rom.bytes, Box::new(MemorySaveStore::default())).unwrap();
        if remastered {
            let mut table = HookTable::new();
            ssd_game::cheats::install(&mut table);
            ssd_game::mods::install(&mut table);
            machine.set_hook_table(Some(table));
        }
        while machine.frame_count() < BOOT_FRAMES {
            machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }
        let stops = Stops { instructions: Some(1), ..Stops::default() };
        let stopped = machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 4).unwrap();
        assert!(matches!(stopped, Stopped::Instructions), "{stopped:?}");
        let mut rig = Self { machine, remastered };
        if remastered {
            rig.apply(ssd_game::cheats::block_events(&Cheats::neutral()));
        }
        rig
    }

    fn apply(&mut self, events: Vec<HostEvent>) {
        for event in events {
            if let HostEvent::Wram { address, bytes } = event {
                self.write(address, &bytes);
            }
        }
    }

    /// What the host does before each frame of a Remastered run.
    fn frame_events(&mut self) {
        if self.remastered {
            let events = ssd_game::cheats::frame_events(self.machine.wram());
            self.apply(events);
        }
    }

    fn write(&mut self, address: u32, bytes: &[u8]) {
        self.machine.write_wram(address, bytes).unwrap();
    }

    fn byte(&self, address: u32) -> u8 {
        self.machine.wram()[(address - 0x7E_0000) as usize]
    }

    /// Runs the code at `entry` as a subroutine (`JSL`), to its `RTL`.
    fn call(&mut self, entry: u32) {
        self.write(CALL, &[0x22, entry as u8, (entry >> 8) as u8, (entry >> 16) as u8]);
        let mut registers = self.machine.cpu_registers();
        registers.pbr = (CALL >> 16) as u8;
        registers.pc = (CALL & 0xFFFF) as u16;
        registers.dbr = 0;
        registers.d = 0;
        registers.p = StatusRegister::from(0x24);
        self.machine.set_cpu_registers(registers);
        self.machine.set_breakpoint(BACK);
        // (the interrupts are masked, so no frame of the game runs in between)
        let stops = Stops { breakpoint: true, ..Stops::default() };
        let stopped =
            self.machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 4).unwrap();
        self.machine.clear_breakpoint(BACK);
        assert!(matches!(stopped, Stopped::Breakpoint { .. }), "${entry:06X}: {stopped:?}");
    }

    fn member(&mut self, slot: u32, character: u8, level: u8) {
        let mut record = [0_u8; 0x20];
        (record[0], record[1], record[2], record[0x1C]) = (0xC0, character, level, character);
        self.write(PARTY + slot * 0x20, &record);
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_level_does_not_stop_the_random_battles_in_remastered() {
    let (mut classic, mut remastered) = (Rig::new(false), Rig::new(true));
    let after = |rig: &mut Rig, map: u8, goku: u8, piccolo: u8| {
        rig.write(PARTY, &[0; 0x120]);
        rig.member(0, GOKU, goku);
        rig.member(1, PICCOLO, piccolo);
        rig.write(MAP_ID, &[map]);
        rig.write(LEVEL, &[1]);
        rig.write(ZONE, &[1]);
        rig.call(0x02_D428);
        (rig.byte(LEVEL), rig.byte(ZONE))
    };
    for map in [0, 2] {
        for (goku, piccolo, stops) in [(4, 3, false), (5, 3, true), (4, 4, true), (12, 12, true)] {
            let label = format!("map {map}, Goku {goku}, Piccolo {piccolo}");
            let expected = if stops { (0, 0) } else { (1, 1) };
            assert_eq!(after(&mut classic, map, goku, piccolo), expected, "{label}: Classic");
            assert_eq!(after(&mut remastered, map, goku, piccolo), (1, 1), "{label}: Remastered");
        }
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_battle_in_fast_flight_is_not_followed_by_another_on_the_first_step_in_remastered() {
    let (mut classic, mut remastered) = (Rig::new(false), Rig::new(true));
    // The end of a battle's start for the random byte `random`, a frame boundary, and the zone's update on the map after the
    // battle: whether one more battle is sure at the first step (the timer at 0 and the level at its most, 15).
    let sure = |rig: &mut Rig, random: u8| {
        rig.write(PARTY, &[0; 0x120]);
        rig.member(0, GOKU, 1);
        rig.member(1, PICCOLO, 1);
        rig.write(MAP_ID, &[0]);
        rig.write(FLIGHT, &[0x41]);
        rig.write(QUEUE, &[0]);
        rig.write(RANDOM, &[random]);
        rig.call(0x02_D262);
        rig.frame_events();
        rig.write(TIMER, &[59]);
        for at in LEADER {
            rig.write(at, &[4]);
        }
        rig.call(0x02_D38B);
        assert_ne!(rig.byte(ZONE), 0, "the leader stands in a zone with battles");
        let (timer, level) = (rig.byte(TIMER), rig.byte(LEVEL));
        assert!((timer, level) == (0, 15) || (timer, level) == (59, 3), "{timer} {level}");
        level == 15
    };
    let count = |rig: &mut Rig| (0..8).filter(|&random| sure(rig, random)).count();
    assert_eq!(count(&mut classic), 4, "the original: half of the draws bring another battle");
    assert_eq!(count(&mut remastered), 0, "Remastered: none does");
}
