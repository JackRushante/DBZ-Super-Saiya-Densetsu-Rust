//! Keyboard and gamepad to SNES joypad mapping (the map itself is `options::controls::Bindings`, the Controls
//! page's data). Each controller, the keyboard and touch keep their own held buttons.

use crate::options::controls::Bindings;
use sdl3::gamepad::{Axis, Button};
use sdl3::joystick::JoystickId;
use sdl3::keyboard::Scancode;
use ssd_oracle::Joypad;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PadButton {
    Up,
    Down,
    Left,
    Right,
    A,
    B,
    X,
    Y,
    L,
    R,
    Start,
    Select,
}

const ALL: [PadButton; 12] = [
    PadButton::Up,
    PadButton::Down,
    PadButton::Left,
    PadButton::Right,
    PadButton::A,
    PadButton::B,
    PadButton::X,
    PadButton::Y,
    PadButton::L,
    PadButton::R,
    PadButton::Start,
    PadButton::Select,
];

#[derive(Default)]
pub struct InputState {
    keys: [bool; 12],
    pads: BTreeMap<JoystickId, GamepadState>,
    /// The touch controls (M9), in the order of [`ALL`].
    touch: [bool; 12],
}

#[derive(Default)]
struct GamepadState {
    buttons: [bool; 12],
    /// The directions the left stick holds: up, down, left, right.
    stick: [bool; 4],
    /// Where the left stick stands: its two axes, as the gamepad says them.
    tilt: (i16, i16),
}

/// How far the left stick goes before it counts: a third of its way.
pub(crate) const STICK_DEAD: f32 = 11_000.0;
/// The sine of 22.5 degrees: how much of the tilt a direction needs.
const STICK_SIDE: f32 = 0.382_683_43;

fn idx(b: PadButton) -> usize {
    ALL.iter().position(|&x| x == b).expect("listed")
}

/// Until SDL opens a newly connected Android gamepad, its joystick driver sends East and Select
/// as keyboard Escape. The raw Android key code still tells those presses from the Quit shortcut.
#[cfg(any(target_os = "android", test))]
pub(crate) fn pad_escape(sc: Scancode, raw: u16) -> bool {
    // android/keycodes.h. SDL treats a gamepad's Back as Select too.
    const AKEYCODE_BACK: u16 = 4;
    const AKEYCODE_BUTTON_B: u16 = 97;
    const AKEYCODE_BUTTON_SELECT: u16 = 109;
    sc == Scancode::Escape
        && matches!(raw, AKEYCODE_BACK | AKEYCODE_BUTTON_B | AKEYCODE_BUTTON_SELECT)
}

impl InputState {
    pub fn key(&mut self, bindings: &Bindings, sc: Scancode, pressed: bool) {
        if let Some(b) = bindings.key_button(sc) {
            self.keys[idx(b)] = pressed;
        }
    }

    pub fn gamepad_button(
        &mut self,
        which: JoystickId,
        bindings: &Bindings,
        b: Button,
        pressed: bool,
    ) {
        if let Some(b) = bindings.pad_button(b) {
            self.pads.entry(which).or_default().buttons[idx(b)] = pressed;
        }
    }

    /// The left stick moved along one of its axes: past the dead zone it is the d-pad, in eight directions. It
    /// returns whether the stick now holds a direction. The other axes do nothing.
    pub fn gamepad_axis(&mut self, which: JoystickId, axis: Axis, value: i16) -> bool {
        let pad = self.pads.entry(which).or_default();
        match axis {
            Axis::LeftX => pad.tilt.0 = value,
            Axis::LeftY => pad.tilt.1 = value,
            _ => return false,
        }
        let (x, y) = (f32::from(pad.tilt.0), f32::from(pad.tilt.1));
        let far = x.hypot(y);
        // A direction is held within 67.5 degrees of it, so a diagonal holds its two.
        let toward = |part: f32| far >= STICK_DEAD && part > far * STICK_SIDE;
        pad.stick = [toward(-y), toward(y), toward(-x), toward(x)];
        pad.stick.contains(&true)
    }

    /// Unplugging a controller releases only the buttons and stick it held.
    pub fn remove_gamepad(&mut self, which: JoystickId) {
        self.pads.remove(&which);
    }

    /// The buttons the touch controls hold now (in the order up, down, left, right, A, B, X, Y, L, R, Start, Select).
    pub fn set_touch(&mut self, held: [bool; 12]) {
        self.touch = held;
    }

    /// Release everything when focus is lost or the bindings change.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn joypad(&self) -> Joypad {
        let on = |b: PadButton| {
            let at = idx(b);
            // The directions are the first four of the list.
            self.keys[at]
                || self.touch[at]
                || self.pads.values().any(|pad| pad.buttons[at] || pad.stick.get(at) == Some(&true))
        };
        Joypad {
            up: on(PadButton::Up),
            down: on(PadButton::Down),
            left: on(PadButton::Left),
            right: on(PadButton::Right),
            a: on(PadButton::A),
            b: on(PadButton::B),
            x: on(PadButton::X),
            y: on(PadButton::Y),
            l: on(PadButton::L),
            r: on(PadButton::R),
            start: on(PadButton::Start),
            select: on(PadButton::Select),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdl3::keyboard::Scancode;

    const PAD: JoystickId = JoystickId::new(1);

    #[test]
    fn only_a_pads_escape_is_ignored_while_it_connects() {
        for raw in [4, 97, 109] {
            assert!(pad_escape(Scancode::Escape, raw));
        }
        assert!(!pad_escape(Scancode::Escape, 111), "a keyboard's Escape still quits");
        assert!(!pad_escape(Scancode::AcBack, 4), "Android Back still opens the touch menu");
    }

    #[test]
    fn the_left_stick_is_the_d_pad_past_a_dead_zone() {
        let mut input = InputState::default();
        let held = |input: &InputState| {
            let pad = input.joypad();
            [pad.up, pad.down, pad.left, pad.right]
        };
        assert!(!input.gamepad_axis(PAD, Axis::LeftX, 6_000), "a stick that rests off centre");
        assert_eq!(held(&input), [false; 4]);
        assert!(input.gamepad_axis(PAD, Axis::LeftX, 30_000));
        assert_eq!(held(&input), [false, false, false, true]);
        input.gamepad_axis(PAD, Axis::LeftY, -30_000);
        assert_eq!(held(&input), [true, false, false, true], "a diagonal holds both");
        input.gamepad_axis(PAD, Axis::LeftY, 5_000);
        assert_eq!(held(&input), [false, false, false, true], "a little off the axis is the axis");
        input.gamepad_axis(PAD, Axis::LeftX, i16::MIN);
        input.gamepad_axis(PAD, Axis::LeftY, i16::MAX);
        assert_eq!(held(&input), [false, true, true, false]);
        input.gamepad_axis(PAD, Axis::LeftX, 0);
        input.gamepad_axis(PAD, Axis::LeftY, 0);
        assert_eq!(held(&input), [false; 4]);
        input.gamepad_axis(PAD, Axis::RightX, 30_000);
        assert_eq!(held(&input), [false; 4], "the right stick is not the d-pad");
    }
    use ssd_menus::options::{
        Values,
        controls::{self, Device},
    };

    #[test]
    fn keyboard_and_gamepad_combine_and_release_independently() {
        let map = Bindings::default();
        let mut s = InputState::default();
        s.key(&map, Scancode::X, true);
        s.gamepad_button(PAD, &map, sdl3::gamepad::Button::East, true);
        assert!(s.joypad().a);
        s.key(&map, Scancode::X, false);
        assert!(s.joypad().a, "gamepad still holds A");
        s.gamepad_button(PAD, &map, sdl3::gamepad::Button::East, false);
        assert!(!s.joypad().a);
    }

    #[test]
    fn releasing_or_unplugging_one_gamepad_leaves_other_devices_held() {
        let mut input = InputState::default();
        let map = Bindings::default();
        let other = JoystickId::new(2);
        input.key(&map, Scancode::X, true);
        input.gamepad_button(PAD, &map, Button::DPadRight, true);
        input.gamepad_button(other, &map, Button::DPadRight, true);
        input.gamepad_button(other, &map, Button::DPadRight, false);
        assert!(input.joypad().right);
        input.gamepad_axis(PAD, Axis::LeftY, i16::MIN);
        input.gamepad_axis(other, Axis::LeftY, i16::MAX);
        input.remove_gamepad(other);
        let held = input.joypad();
        assert!(held.a && held.right && held.up && !held.down);
        input.remove_gamepad(PAD);
        let held = input.joypad();
        assert!(held.a && !held.right && !held.up);
        input.clear();
        assert_eq!(input.joypad(), Joypad::default());
    }

    #[test]
    fn a_remapped_key_drives_the_joypad_and_the_old_one_does_not() {
        let mut values = Values::new();
        controls::assign(&mut values, Device::Keyboard, 1, 9).unwrap();
        let map = Bindings::from_values(&values);
        let mut s = InputState::default();
        s.key(&map, Scancode::F, true);
        assert!(s.joypad().a);
        s.key(&map, Scancode::F, false);
        s.key(&map, Scancode::X, true);
        assert!(!s.joypad().a, "X is free now");
        assert_eq!(s.joypad(), ssd_oracle::Joypad::default());
    }
}
