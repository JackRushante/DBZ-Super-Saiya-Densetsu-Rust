//! The scene stills of the packs: the commands `still` (`$44`) and `still.off` (`$45`) of the scene language
//! (`docs/mods/scenes.md`, "Scene stills"). The game draws nothing for them. They keep the state of the still in work
//! RAM ([`ssd_mod::still`]), which the Enhanced picture reads and draws.
//!
//! [`super::scene_ext`] runs them: a frame of a scene's command in progress is a frame of the still's fade and pan
//! ([`tick`]; the dispatch runs while a command waits, so a message or a `wait` keeps them moving). Without a still
//! on screen nothing here writes anything. The still goes when the scene ends (`end`, `chapter.end`), when a battle
//! starts, and at the boot.

use super::scene_ext::Bus;
use ssd_mod::still::{Pan, STATE, STATE_LEN, State};

/// The still on screen, if one is.
pub(super) fn state(bus: &impl Bus) -> Option<State> {
    let bytes: [u8; STATE_LEN] = std::array::from_fn(|k| bus.read(STATE + k as u32));
    State::from_bytes(&bytes)
}

fn write(bus: &mut impl Bus, bytes: [u8; STATE_LEN]) {
    for (k, byte) in bytes.into_iter().enumerate() {
        bus.write(STATE + k as u32, byte);
    }
}

/// `still id, pan` (see [`State::show`]).
pub(super) fn show(bus: &mut impl Bus, id: u8, pan: u8) {
    let next = State::show(state(bus), id, Pan::from_value(pan));
    write(bus, next.to_bytes());
}

/// `still.off`: the still on screen fades out.
pub(super) fn off(bus: &mut impl Bus) {
    if let Some(shown) = state(bus) {
        write(bus, shown.leave().to_bytes());
    }
}

/// Takes the still away at once.
pub(super) fn clear(bus: &mut impl Bus) {
    if state(bus).is_some() {
        write(bus, [0; STATE_LEN]);
    }
}

/// A frame of the still's fade and pan.
pub(super) fn tick(bus: &mut impl Bus) {
    let Some(shown) = state(bus) else { return };
    match shown.tick() {
        Some(next) => write(bus, next.to_bytes()),
        None => clear(bus),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::scene_ext::tests::Memory;
    use ssd_mod::still::{FADE_FRAMES, Pan, STATE_LEN};

    #[test]
    fn a_still_is_shown_ticks_to_full_and_goes_after_still_off() {
        let mut memory = Memory::default();
        show(&mut memory, 5, 2);
        let shown = state(&memory).unwrap();
        assert_eq!((shown.id, shown.pan, shown.level, shown.leaving), (5, Pan::Left, 0, false));
        for _ in 0..FADE_FRAMES {
            tick(&mut memory);
        }
        assert_eq!(state(&memory).unwrap().level, FADE_FRAMES);
        off(&mut memory);
        assert!(state(&memory).unwrap().leaving, "it fades out");
        for _ in 1..FADE_FRAMES {
            tick(&mut memory);
        }
        assert_eq!(state(&memory).unwrap().level, 1);
        tick(&mut memory);
        assert_eq!(state(&memory), None, "gone");
    }

    #[test]
    fn without_a_still_nothing_is_written() {
        let mut memory = Memory::default();
        tick(&mut memory);
        off(&mut memory);
        clear(&mut memory);
        assert!(memory.0.is_empty(), "{:?}", memory.0);
    }

    #[test]
    fn a_cleared_still_leaves_no_marker() {
        let mut memory = Memory::default();
        show(&mut memory, 1, 0);
        clear(&mut memory);
        assert_eq!(state(&memory), None);
        assert!((0..STATE_LEN as u32).all(|k| memory.read(STATE + k) == 0));
    }
}
