//! What the game did, for the log: the title reached, the maps, scenes and game modes it went through, and its battles.
//! Looked at once per frame, written only when something changed.

use crate::logger;
use ssd_game::data as d;
use std::time::Instant;

/// The scene the game plays.
const SCENE_ID: u32 = 0x7E_01D8;
/// The first frames of a boot hold whatever the work RAM had: nothing of them is told.
const SETTLED_AFTER: u32 = 60;
/// A run that has drawn this many frames got going, whether or not it passed the title screen.
const RUNNING_AFTER: u32 = 300;

#[derive(Default)]
pub struct Journal {
    /// The game mode, the map and the scene last seen.
    seen: Option<(u8, u8, u8)>,
    battle: Option<Instant>,
    title: bool,
    frames: u32,
    /// The cartridge save last seen, looked at once a second.
    sram: Vec<u8>,
    since_sram: u32,
}

impl Journal {
    /// Looks at the work RAM and the cartridge save after a frame.
    pub fn frame(&mut self, wram: &[u8], sram: &[u8]) {
        self.since_sram += 1;
        if self.sram.is_empty() || self.since_sram >= 60 {
            self.since_sram = 0;
            if self.sram != sram {
                if !self.sram.is_empty() {
                    log::info!(
                        "the cartridge save changed (map {})",
                        wram.get((d::MAP_ID - 0x7E_0000) as usize).copied().unwrap_or(0)
                    );
                }
                sram.clone_into(&mut self.sram);
            }
        }
        let byte = |address: u32| wram.get((address - 0x7E_0000) as usize).copied().unwrap_or(0);
        let now = (byte(d::GAME_MODE) & 0x7F, byte(d::MAP_ID), byte(SCENE_ID));
        if self.frames < RUNNING_AFTER {
            self.frames += 1;
            if self.frames == RUNNING_AFTER {
                logger::mark(logger::Stage::Running);
            }
        }
        if self.frames < SETTLED_AFTER {
            return;
        }
        if !self.title && crate::hd::on_title(wram) {
            self.title = true;
            log::info!("the title screen is reached");
            logger::mark(logger::Stage::Running);
        }
        let battle = ssd_game::gameplay::in_battle(wram);
        match self.battle {
            None if battle => {
                self.battle = Some(Instant::now());
                log::info!("battle: started (map {}, scene {})", now.1, now.2);
            }
            Some(since) if !battle => {
                self.battle = None;
                log::info!("battle: ended after {} s", since.elapsed().as_secs());
            }
            _ => {}
        }
        if self.seen == Some(now) {
            return;
        }
        // The first look says nothing yet.
        if let Some((mode, map, scene)) = self.seen {
            if map != now.1 {
                log::info!("map {map} -> {}", now.1);
            }
            if scene != now.2 {
                log::info!("scene {scene} -> {}", now.2);
            }
            // A battle goes back and forth between its modes all the time.
            if mode != now.0 && self.battle.is_none() {
                log::info!("game mode {mode:#04x} -> {:#04x}", now.0);
            }
        }
        self.seen = Some(now);
    }
}
