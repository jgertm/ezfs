//! Pilot input: from the devices to the simulation's controls. Pure
//! functions over plain data; the page gathers the keys, the mouse and
//! the pads (`app/src/gamepad.rs`) and calls in here once a frame.
//!
//! `function` is the list of what a control can do. The files in
//! `input/devices/` say what does what, one for each keyboard, mouse,
//! gamepad and joystick, and `device` reads them. `gamepad` follows the
//! pads, and `controls` below combines them with the keys.

pub mod device;
pub mod family;
pub mod function;
pub mod gamepad;
pub mod help;
pub mod layout;
pub mod lever;
pub mod mouse;
pub mod press;
pub mod readout;
pub mod setup;
pub mod steps;
pub mod throttle;
pub mod touch;
pub mod tuning;
pub mod trim;

use std::collections::HashSet;

use sim::Controls;

use function::{Pair, active};

pub use function::{Command, Duty, Function, Menu};
pub use gamepad::{Pad, Saved, Tracking};
pub use help::help;
pub use layout::Layout;
pub use setup::Setup;

/// Keys currently held, as `KeyboardEvent.code` values.
pub type Keys = HashSet<String>;

/// How far each trim goes either way: the trim's whole travel
/// (`sim::Controls::trim`, `roll_trim`, `yaw_trim`).
pub const TRIM_RANGE: f64 = 1.0;

/// How fast a held key builds the pilot's force on the stick or pedal,
/// and how fast it eases off when the key is released, in the pilot's
/// full force per second (`sim::controls`).
const KEY_RATE: f64 = 1.5;
const KEY_RETURN_RATE: f64 = 3.0;

/// How fast a held key moves the throttle,
/// per second: two seconds from idle to full.
pub const THROTTLE_RATE: f64 = 0.5;

/// Everything the pilot is doing in one frame.
#[derive(Clone, Copy, Debug)]
pub struct Inputs<'a> {
    pub keys: &'a Keys,
    /// The gamepad that flies, in the standard layout, and the same pad
    /// a frame ago: `Tracking`'s two fields.
    pub pad: Option<&'a Pad>,
    pub pad_before: Option<&'a Pad>,
    /// What the pilot is at: which bindings are in force.
    pub duty: Duty,
}

impl<'a> Inputs<'a> {
    pub fn new(keys: &'a Keys, tracking: &'a Tracking) -> Inputs<'a> {
        Inputs {
            keys,
            pad: tracking.pad.as_ref(),
            pad_before: tracking.before.as_ref(),
            duty: Duty::Flight,
        }
    }

    pub fn at(self, duty: Duty) -> Inputs<'a> {
        Inputs { duty, ..self }
    }
}

/// The controls of the keyboard that a key is: by its code (the physical
/// key) or the character it types (`KeyboardEvent.key`), as the file
/// names it.
fn key_controls<'a>(code: &'a str, key: &'a str) -> impl Iterator<Item = &'static device::Control> + 'a {
    device::keyboard().controls.iter().filter(move |c| matches!(&c.at, device::At::Key(at) if at == code || at == key))
}

/// The functions a key has, by its code: one that goes down for pitch or
/// roll takes its axis from the mouse (`mouse::key_takes`).
pub fn key_functions(code: &str) -> impl Iterator<Item = Function> + '_ {
    key_controls(code, code).flat_map(|c| c.does.iter().copied())
}

/// The command a key gives when it goes down, if any.
pub fn key_command(code: &str, key: &str) -> Option<Command> {
    key_command_at(Duty::Flight, code, key)
}

/// `key_command`, at a duty.
pub fn key_command_at(duty: Duty, code: &str, key: &str) -> Option<Command> {
    key_controls(code, key).flat_map(|c| active(&c.does, duty)).find_map(Function::command)
}

/// Whether a key held has a function.
pub fn key_held(duty: Duty, function: Function, keys: &Keys) -> bool {
    !keys.is_empty()
        && device::keyboard().controls.iter().any(|c| {
            matches!(&c.at, device::At::Key(at) if keys.contains(at)) && active(&c.does, duty).any(|f| f == function)
        })
}

/// What the keys say about a pair: -1, 0 or 1.
fn from_keys(duty: Duty, pair: Pair, keys: &Keys) -> f64 {
    f64::from(key_held(duty, pair.more, keys) as i32 - key_held(duty, pair.less, keys) as i32)
}

/// What a pad says about a pair, -1..1; nothing if there is no pad.
fn from_pad(duty: Duty, pair: Pair, pad: Option<&Pad>) -> f64 {
    let Some(pad) = pad else { return 0.0 };
    let buttons = gamepad::value(pad, duty, pair.more) - gamepad::value(pad, duty, pair.less);
    // A trigger has much less travel than rudder pedals. Give small yaw
    // corrections more room while retaining both stops. This also makes
    // small nose-wheel steering corrections gentler when taxiing.
    let buttons = if pair.more == Function::YawRight { 0.5 * buttons + 0.5 * buttons.powi(3) } else { buttons };
    (buttons + pair.axis.map_or(0.0, |axis| gamepad::axis(pad, axis))).clamp(-1.0, 1.0)
}

/// Where the pilot turns the view, by the sticks, the hats and the keys:
/// right and down positive, 1 at full speed.
pub fn look(inputs: &Inputs) -> (f64, f64) {
    let of = |pair| (from_keys(inputs.duty, pair, inputs.keys) + from_pad(inputs.duty, pair, inputs.pad)).clamp(-1.0, 1.0);
    (of(function::LOOK_X), of(function::LOOK_Y))
}

fn toward(current: f64, target: f64, rate: f64, dt: f64) -> f64 {
    current + (target - current).clamp(-rate * dt, rate * dt)
}

/// Whether the pilot holds the guns' trigger.
pub fn trigger(inputs: &Inputs) -> bool {
    key_held(inputs.duty, Function::Fire, inputs.keys) || inputs.pad.is_some_and(|pad| gamepad::value(pad, inputs.duty, Function::Fire) > gamepad::PRESSED)
}

/// Turns what the pilot is doing into controls, `dt` seconds after
/// `previous`.
///
/// The stick and pedals, an axis at a time, are the force the pilot
/// applies, a fraction of all a pilot has (`sim::controls`): where the
/// control then goes is the simulation's business, between that force
/// and the air on the surfaces. Nothing pushes back on a key or a
/// thumb, so the input is the force, not a position.
///
/// - A deflected gamepad stick is the force, there and then: the
///   pilot's thumb is doing the shaping. It wins over the keys, so the
///   two never pull against each other.
/// - A key is all or nothing, so with the gamepad's stick at rest the
///   force builds toward a held key's full force at a limited rate and
///   eases off when it is released: hands off, the control floats.
/// - A gamepad stick that was let go of since the last frame takes the
///   force off with it at once, not at the keys' rate.
///
/// Keyboard throttle moves at a rate while held, the trims by `trim`'s
/// law for how long they have been held (`holds`, returned with the
/// controls). Bumper throttle gestures are applied separately by the
/// session using `throttle::Throttle`. The brakes take the harder of the
/// devices.
pub fn controls(previous: &Controls, holds: &trim::Holds, inputs: &Inputs, dt: f64) -> (Controls, trim::Holds) {
    let keys = |pair| from_keys(inputs.duty, pair, inputs.keys);
    let pad = |pair| from_pad(inputs.duty, pair, inputs.pad);
    let one = |function| inputs.pad.map_or(0.0, |pad| gamepad::value(pad, inputs.duty, function));
    let stick = |current: f64, pair: Pair| {
        let held = keys(pair);
        if !keys_give(pair, inputs) {
            return pad(pair);
        }
        let released = from_pad(inputs.duty, pair, inputs.pad_before) != 0.0;
        let from = if released { 0.0 } else { current };
        toward(from, held, if held == 0.0 { KEY_RETURN_RATE } else { KEY_RATE }, dt)
    };
    let rate = |pair| (keys(pair) + pad(pair)).clamp(-1.0, 1.0);
    let (pitch_hold, pitch_trim) = trim::advance(holds.pitch, rate(function::TRIM), dt);
    let (roll_hold, roll_trim) = trim::advance(holds.roll, rate(function::ROLL_TRIM), dt);
    let (yaw_hold, yaw_trim) = trim::advance(holds.yaw, rate(function::YAW_TRIM), dt);
    let controls = Controls {
        pitch: stick(previous.pitch, function::PITCH),
        roll: stick(previous.roll, function::ROLL),
        yaw: stick(previous.yaw, function::YAW),
        throttle: (previous.throttle + THROTTLE_RATE * dt * keys(function::THROTTLE)).clamp(0.0, 1.0),
        trim: (previous.trim + pitch_trim).clamp(-TRIM_RANGE, TRIM_RANGE),
        brake: f64::from(key_held(inputs.duty, Function::Brake, inputs.keys) as i32).max(one(Function::Brake)),
        // Moved by commands, not held inputs.
        flaps: previous.flaps,
        cutoff: previous.cutoff,
        shut: previous.shut,
        gear: previous.gear,
        airbrake: previous.airbrake,
        spoilers_armed: previous.spoilers_armed,
        autobrake: previous.autobrake,
        reverse: previous.reverse,
        damper_off: previous.damper_off,
        governor_off: previous.governor_off,
        grip: previous.grip,
        roll_trim: (previous.roll_trim + roll_trim).clamp(-TRIM_RANGE, TRIM_RANGE),
        yaw_trim: (previous.yaw_trim + yaw_trim).clamp(-TRIM_RANGE, TRIM_RANGE),
        // The pilot's hands and feet are forces.
        by_position: false,
    };
    (controls, trim::Holds { pitch: pitch_hold, roll: roll_hold, yaw: yaw_hold })
}

/// How far a pair of buttons is held, by keys or by a pad, -1 to 1.
pub fn held(pair: Pair, inputs: &Inputs) -> f64 {
    let key = |function| key_held(inputs.duty, function, inputs.keys) as i32;
    (f64::from(key(pair.more) - key(pair.less)) + from_pad(inputs.duty, pair, inputs.pad)).clamp(-1.0, 1.0)
}

/// Whether the force on a sprung control is the keys': no pad has it.
pub fn keys_give(pair: Pair, inputs: &Inputs) -> bool {
    let one = |function| inputs.pad.map_or(0.0, |pad| gamepad::value(pad, inputs.duty, function));
    // Both pedals, or both ways of a pair, are the pilot's too.
    from_pad(inputs.duty, pair, inputs.pad) == 0.0 && one(pair.more) == 0.0 && one(pair.less) == 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f64 = 1.0 / 60.0;

    fn resting() -> Pad {
        Pad {
            mapping: "standard".into(),
            axes: vec![0.0; 4],
            buttons: vec![0.0; 17],
            ..Pad::default()
        }
    }

    fn pad(axes: &[(usize, f64)], buttons: &[(usize, f64)]) -> Pad {
        let mut pad = resting();
        for &(axis, value) in axes {
            pad.axes[axis] = value;
        }
        for &(button, value) in buttons {
            pad.buttons[button] = value;
        }
        pad
    }

    fn keys(codes: &[&str]) -> Keys {
        codes.iter().map(|code| code.to_string()).collect()
    }

    /// The controls after holding the same inputs for `frames` frames.
    fn hold(start: Controls, keys: &Keys, pad: Option<&Pad>, frames: usize) -> Controls {
        let inputs = Inputs { keys, pad, pad_before: pad, duty: Default::default() };
        let (c, _) = (0..frames).fold((start, trim::Holds::default()), |(c, h), _| controls(&c, &h, &inputs, FRAME));
        c
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn every_command_has_its_key() {
        assert_eq!(key_command("Digit1", ""), Some(Command::ToggleActions));
        assert_eq!(key_command("Backspace", ""), None);
        assert_eq!(key_command("Digit2", ""), None);
        assert_eq!(key_command("KeyC", ""), Some(Command::ToggleCamera));
        assert_eq!(key_command("KeyP", ""), Some(Command::TogglePause));
        // "?" is a character, wherever it is on the keyboard: Shift and
        // Slash on a US one, Shift and Minus on a German one.
        assert_eq!(key_command("Slash", "?"), Some(Command::ToggleHelp));
        assert_eq!(key_command("Minus", "?"), Some(Command::ToggleHelp));
        assert_eq!(key_command("Slash", "/"), None);
        assert_eq!(key_command("KeyB", "b"), Some(Command::Menu(Menu::Loading)));
        assert_eq!(key_command("KeyO", "o"), Some(Command::Menu(Menu::Weather)));
        assert_eq!(key_command("KeyL", "l"), Some(Command::Menu(Menu::Aircraft)));
        assert_eq!(key_command("KeyI", "i"), Some(Command::Menu(Menu::Airport)));
        assert_eq!(key_command("KeyM", ""), Some(Command::SetUpPad));
        assert_eq!(key_command("KeyZ", ""), Some(Command::FlapsUp));
        assert_eq!(key_command("KeyX", ""), Some(Command::FlapsDown));
        assert_eq!(key_command("KeyK", ""), Some(Command::ToggleFuel));
        // Keys that are held, not pressed.
        assert_eq!(key_command("Space", ""), None);
        assert_eq!(key_command("KeyW", ""), None);
    }

    #[test]
    fn keys_move_the_stick_at_a_limited_rate_and_it_springs_back() {
        let none = keys(&[]);
        let back = keys(&["KeyS"]);
        let c = hold(Controls::default(), &back, None, 1);
        assert!(close(c.pitch, KEY_RATE * FRAME));
        let c = hold(c, &back, None, 120);
        assert_eq!(c.pitch, 1.0);
        let c = hold(c, &none, None, 1);
        assert!(close(c.pitch, 1.0 - KEY_RETURN_RATE * FRAME));
        assert_eq!(hold(c, &none, None, 60).pitch, 0.0);
        // A pad lying untouched changes none of this.
        let c = hold(Controls::default(), &back, Some(&resting()), 1);
        assert!(close(c.pitch, KEY_RATE * FRAME));
    }

    #[test]
    fn the_gamepad_stick_is_the_control_position() {
        let none = keys(&[]);
        // Full back and full right, in one frame; pulling back pitches up.
        let c = hold(Controls::default(), &none, Some(&pad(&[(1, 1.0)], &[])), 1);
        assert_eq!((c.pitch, c.roll, c.yaw), (1.0, 0.0, 0.0));
        let c = hold(Controls::default(), &none, Some(&pad(&[(0, 1.0)], &[])), 1);
        assert_eq!((c.pitch, c.roll), (0.0, 1.0));
        // Forward and left; the left trigger is left pedal.
        let c = hold(Controls::default(), &none, Some(&pad(&[(1, -1.0)], &[(6, 1.0)])), 1);
        assert_eq!((c.pitch, c.roll, c.yaw), (-1.0, 0.0, -1.0));
        // Part of the way is part of the way, from the first frame on.
        let half = gamepad::STICK_DEADZONE + (1.0 - gamepad::STICK_DEADZONE) / 2.0;
        let c = hold(Controls::default(), &none, Some(&pad(&[(1, half)], &[])), 1);
        assert!(close(c.pitch, gamepad::curve(0.5)));
        // Camera axes never change flight controls.
        let c = hold(Controls::default(), &none, Some(&pad(&[(3, 1.0)], &[])), 60);
        assert_eq!(c, Controls::default());
    }

    /// The twist of a joystick is gentle about the middle, rises all the
    /// way, and has its stops.
    #[test]
    fn the_twist_is_gentle_about_the_middle() {
        let twist = |x: f64| gamepad::twist(&Pad { axes: vec![0.0, 0.0, 0.0, 0.0, x], ..resting() });
        let linear = |x: f64| gamepad::button(&pad(&[], &[(7, x)]), 7);
        assert_eq!([-1.0, 0.0, 1.0].map(twist), [-1.0, 0.0, 1.0]);
        assert!(twist(0.2) > 0.0 && twist(0.2) < 0.35 * linear(0.2), "{}", twist(0.2));
        assert!((1..=100).all(|i| twist(f64::from(i) / 100.0) >= twist(f64::from(i - 1) / 100.0)));
        assert!(close(twist(-0.5), -twist(0.5)));
    }

    #[test]
    fn yaw_has_fine_travel_and_keeps_both_stops() {
        let none = keys(&[]);
        let yaw = |x: f64| hold(Controls::default(), &none, Some(&pad(&[], &[(if x >= 0.0 { 7 } else { 6 }, x.abs())])), 1).yaw;
        assert_eq!(yaw(0.0), 0.0);
        assert_eq!(yaw(1.0), 1.0);
        assert_eq!(yaw(-1.0), -1.0);
        let small = yaw(0.25);
        assert!(small > 0.0 && small < gamepad::button(&pad(&[], &[(7, 0.25)]), 7));
        assert!(close(yaw(-0.25), -small));
    }

    #[test]
    fn letting_go_of_the_gamepad_stick_centres_at_once() {
        let none = keys(&[]);
        let pulled = pad(&[(1, 1.0)], &[]);
        let c = hold(Controls::default(), &none, Some(&pulled), 10);
        let rest = resting();
        let inputs = Inputs { keys: &none, pad: Some(&rest), pad_before: Some(&pulled), duty: Default::default() };
        assert_eq!(controls(&c, &Default::default(), &inputs, FRAME).0.pitch, 0.0);
        // A pad unplugged while deflected leaves the control to spring back.
        let inputs = Inputs { keys: &none, pad: None, pad_before: None, duty: Default::default() };
        assert!(controls(&c, &Default::default(), &inputs, FRAME).0.pitch < 1.0);
    }

    #[test]
    fn whichever_device_is_deflected_has_the_axis() {
        // Keys hold full forward; the stick asks for a little back.
        let forward = keys(&["KeyW", "KeyA"]);
        let c = hold(Controls::default(), &forward, None, 120);
        assert_eq!((c.pitch, c.roll), (-1.0, -1.0));
        let a_little = pad(&[(1, 0.5)], &[]);
        let c = hold(c, &forward, Some(&a_little), 1);
        assert!(c.pitch > 0.0 && c.pitch < 0.5, "{}", c.pitch);
        // Per axis: the stick is not deflected in roll, so the key keeps it.
        assert_eq!(c.roll, -1.0);
        // The stick's value does not creep toward the key's while both are held.
        assert_eq!(hold(c, &forward, Some(&a_little), 60).pitch, c.pitch);
        // Stick released with the key still down: the key takes over from
        // the centre, at its own rate.
        let rest = resting();
        let inputs = Inputs { keys: &forward, pad: Some(&rest), pad_before: Some(&a_little), duty: Default::default() };
        assert!(close(controls(&c, &Default::default(), &inputs, FRAME).0.pitch, -KEY_RATE * FRAME));
    }

    #[test]
    fn triggers_are_analog_differential_rudder_and_never_throttle() {
        let none = keys(&[]);
        let half = gamepad::TRIGGER_DEADZONE + (1.0 - gamepad::TRIGGER_DEADZONE) / 2.0;
        let c = hold(Controls::default(), &none, Some(&pad(&[], &[(7, half)])), 1);
        assert!(close(c.yaw,0.3125));
        assert_eq!(c.throttle,0.0);
        let c = hold(c, &none, Some(&pad(&[], &[(6,1.0),(7,1.0)])), 1);
        assert_eq!(c.yaw,0.0);
        assert!(close(hold(c, &keys(&["KeyR"]), None,60).throttle,0.5));
    }

    #[test]
    fn the_sideways_d_pad_works_the_flap_lever_once_a_press() {
        let press = |button: usize| {
            let (tracking, _) = gamepad::poll(&Tracking::default(), &[resting()], &gamepad::Saved::new());
            let (tracking, _) = gamepad::poll(&tracking, &[resting()], &gamepad::Saved::new());
            let (tracking, down) = gamepad::poll(&tracking, &[pad(&[], &[(button, 1.0)])], &gamepad::Saved::new());
            let (_, held) = gamepad::poll(&tracking, &[pad(&[], &[(button, 1.0)])], &gamepad::Saved::new());
            (down, held)
        };
        assert_eq!(press(15), (vec![Command::FlapsDown], vec![]));
        assert_eq!(press(14), (vec![Command::FlapsUp], vec![]));
        // Holding the keys or the buttons does not move the lever by
        // itself, and nothing else does either: it stays where a command
        // left it.
        let set = Controls { flaps: 2.0 / 3.0, cutoff: true, ..Controls::default() };
        let c = hold(set, &keys(&["KeyX", "KeyS", "KeyR"]), Some(&pad(&[], &[(5, 1.0)])), 30);
        assert_eq!((c.flaps, c.cutoff), (2.0 / 3.0, true));
    }

    #[test]
    fn the_d_pad_trims_and_a_button_brakes() {
        let none = keys(&[]);
        // Up is nose down, like the stick.
        // Held, it moves by `trim`'s law for how long it is held.
        let c = hold(Controls::default(), &none, Some(&pad(&[], &[(12, 1.0)])), 60);
        assert!(close(c.trim, -trim::travel(1.0)));
        let c = hold(c, &none, Some(&pad(&[], &[(13, 1.0)])), 120);
        assert!(close(c.trim, trim::travel(2.0) - trim::travel(1.0)));
        // A tap is one step, from the keys as from the pad.
        assert!(close(hold(Controls::default(), &keys(&["KeyG"]), None, 1).trim, trim::STEP));
        assert_eq!(hold(c, &none, Some(&pad(&[], &[(13, 1.0)])), 6000).trim, TRIM_RANGE);

        let braking = hold(c, &none, Some(&pad(&[], &[(0, 1.0)])), 1);
        assert_eq!(braking.brake, 1.0);
        assert_eq!(hold(braking, &none, Some(&resting()), 1).brake, 0.0);
        assert_eq!(hold(c, &keys(&["Space"]), Some(&resting()), 1).brake, 1.0);
    }
}
