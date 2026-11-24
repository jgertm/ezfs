//! Gamepads: from what the browser reports to what the bindings ask for.
//!
//! A `Pad` is a snapshot of one gamepad as the Gamepad API gives it. The
//! page takes one of every connected pad each frame; `poll` picks the pad
//! in use, puts it in the standard layout and finds the buttons that
//! went down since the frame before.

use crate::bindings::{Action, BINDINGS, Command, PadInput};

/// One gamepad at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pad {
    /// The browser's number for the pad, which it keeps while connected.
    pub index: u32,
    /// The browser's description of the pad: its name and USB ids.
    pub id: String,
    /// Whether the browser recognised the pad and reports it in the
    /// standard layout (`Gamepad.mapping == "standard"`).
    pub standard: bool,
    /// When the pad's inputs last changed, ms, on the page's clock.
    pub timestamp: f64,
    /// -1..1; sticks are pairs, right and down positive.
    pub axes: Vec<f64>,
    /// 0..1: how far each button is pressed. A switch reports 0 or 1.
    pub buttons: Vec<f64>,
}

/// A stick within this distance of its centre, of a travel of 1, is at
/// rest. Sticks do not return exactly to centre; this is what a worn one
/// may be off by. Microsoft's XInput suggests twice as much (7849 of
/// 32767, `XINPUT_GAMEPAD_LEFT_THUMB_DEADZONE`), which is more than a
/// stick that flies an aircraft should give away.
pub const STICK_DEADZONE: f64 = 0.12;

/// The same for a trigger or other analogue button, of its travel of 1:
/// XInput's `XINPUT_GAMEPAD_TRIGGER_THRESHOLD`, 30 of 255.
pub const TRIGGER_DEADZONE: f64 = 0.12;

/// How much of the stick's response is cubic: see `curve`.
pub const EXPO: f64 = 0.3;

/// A button pressed further than this is down, for a command.
pub const PRESSED: f64 = 0.5;

/// Removes the deadzone from a deflection of 0 or more and stretches the
/// rest over the whole travel, so that the response starts from zero at
/// the deadzone's edge instead of jumping there.
pub fn rescale(deflection: f64, deadzone: f64) -> f64 {
    ((deflection - deadzone) / (1.0 - deadzone)).max(0.0)
}

/// The response curve of a stick, for a deflection of 0..1: the "expo"
/// of radio-control transmitters, `EXPO` parts cubic and the rest linear.
/// With 0.3 the stick is 0.7 times as sensitive around the centre, where
/// a thumb is coarse, and still reaches full travel: half stick gives
/// 0.39.
pub fn curve(deflection: f64) -> f64 {
    EXPO * deflection.powi(3) + (1.0 - EXPO) * deflection
}

/// A stick's position along one axis, -1..1, shaped: deadzone removed,
/// response curve applied.
///
/// The deadzone is a circle around the centre, not a band along each
/// axis, so the direction of a deflection is kept. For that the axis is
/// taken together with the other axis of its stick, which in the
/// standard layout is its neighbour: axes 0 and 1, 2 and 3.
pub fn stick(pad: &Pad, axis: usize) -> f64 {
    let at = |i: usize| pad.axes.get(i).copied().unwrap_or(0.0);
    let (along, across) = (at(axis), at(axis ^ 1));
    let deflection = along.hypot(across);
    let rest = rescale(deflection, STICK_DEADZONE);
    if rest == 0.0 {
        return 0.0;
    }
    // A stick in a square gate reaches further than 1 in its corners;
    // there each axis is still allowed its full travel.
    let shaped = curve(rest.min(1.0)) * rest.max(1.0);
    (along / deflection * shaped).clamp(-1.0, 1.0)
}

/// How far a button is pressed, 0..1, without its deadzone.
pub fn button(pad: &Pad, index: usize) -> f64 {
    let value = pad.buttons.get(index).copied().unwrap_or(0.0);
    rescale(value, TRIGGER_DEADZONE).min(1.0)
}

/// What a gamepad control reads, -1..1, on a pad in the standard layout.
pub fn value(input: PadInput, pad: &Pad) -> f64 {
    match input {
        PadInput::Axis(axis) => stick(pad, axis),
        PadInput::Buttons { positive, negative } => button(pad, positive) - button(pad, negative),
        PadInput::Button(index) => button(pad, index),
    }
}

/// Puts a pad in the standard layout. One the browser recognised is
/// there already. For any other this is a guess, and the page says so:
///
/// - **Eight axes or more** are taken to be in the order the Linux
///   kernel reports an Xbox-style pad: left stick, left trigger, right
///   stick, right trigger, d-pad, with the buttons as A B X Y, the
///   shoulders, back, start, home and the two stick presses. The triggers
///   are axes that rest at -1.
/// - **Fewer** are taken to be the two sticks in axes 0 to 3 and, if
///   there are six, the d-pad in 4 and 5. Buttons keep their numbers.
///
/// The left stick is right on nearly every pad; the rest may not be. A
/// pad that has a mode switch should be put in the mode the browser
/// recognises instead (X-input, on an 8BitDo).
///
/// Values that are not numbers become 0, and the rest are held to their
/// ranges, whatever the layout.
pub fn standardise(pad: &Pad) -> Pad {
    let finite = |v: f64| if v.is_finite() { v } else { 0.0 };
    let axis = |i: usize| finite(pad.axes.get(i).copied().unwrap_or(0.0)).clamp(-1.0, 1.0);
    let raw = |i: usize| finite(pad.buttons.get(i).copied().unwrap_or(0.0)).clamp(0.0, 1.0);
    let known = |axes: Vec<f64>, buttons: Vec<f64>| Pad { axes, buttons, ..pad.clone() };
    if pad.standard {
        return known(
            (0..pad.axes.len()).map(axis).collect(),
            (0..pad.buttons.len()).map(raw).collect(),
        );
    }
    // A d-pad reported as two axes, as its four buttons: up, down, left, right.
    let hat = |x: usize, y: usize| [-axis(y), axis(y), -axis(x), axis(x)].map(|v| v.max(0.0));
    if pad.axes.len() >= 8 {
        let trigger = |i: usize| (axis(i) + 1.0) / 2.0;
        let mut buttons = vec![0.0; 17];
        for (standard, from) in [(0, 0), (1, 1), (2, 2), (3, 3), (4, 4), (5, 5), (8, 6), (9, 7), (16, 8), (10, 9), (11, 10)] {
            buttons[standard] = raw(from);
        }
        buttons[6] = trigger(2);
        buttons[7] = trigger(5);
        buttons[12..16].copy_from_slice(&hat(6, 7));
        known(vec![axis(0), axis(1), axis(3), axis(4)], buttons)
    } else {
        let mut buttons: Vec<f64> = (0..pad.buttons.len().max(16)).map(raw).collect();
        if pad.axes.len() >= 6 {
            for (button, pressed) in buttons[12..16].iter_mut().zip(hat(4, 5)) {
                *button = button.max(pressed);
            }
        }
        known((0..4).map(axis).collect(), buttons)
    }
}

/// Whether anything on a standard-layout pad is held or deflected.
fn in_use(pad: &Pad) -> bool {
    (0..pad.axes.len()).any(|axis| stick(pad, axis) != 0.0) || pad.buttons.iter().any(|&b| b > PRESSED)
}

/// Which of the connected pads, all in the standard layout, flies: the
/// one most recently used. The current pad stays while it is in use or
/// nothing else is; a pad that is picked up takes over, the latest to
/// have changed if there are several.
fn choose<'a>(current: Option<u32>, pads: &'a [Pad]) -> Option<&'a Pad> {
    let latest = |pads: &mut dyn Iterator<Item = &'a Pad>| {
        pads.fold(None, |best: Option<&Pad>, pad| match best {
            Some(best) if best.timestamp >= pad.timestamp => Some(best),
            _ => Some(pad),
        })
    };
    let current = pads.iter().find(|pad| Some(pad.index) == current);
    current
        .filter(|pad| in_use(pad))
        .or_else(|| latest(&mut pads.iter().filter(|pad| in_use(pad))))
        .or(current)
        .or_else(|| latest(&mut pads.iter()))
}

/// The pad that flies, in the standard layout, now and a frame ago.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tracking {
    pub pad: Option<Pad>,
    /// The same pad a frame earlier; `None` in its first frame.
    pub before: Option<Pad>,
}

/// Follows the pads from one frame to the next. `pads` are the connected
/// pads as the browser reports them, in any layout; a pad that was
/// unplugged is simply no longer among them.
///
/// The commands are those whose button went down since the frame before
/// on the same pad, once per press. A button already down when a pad is
/// first seen, or when it takes over from another, does nothing until it
/// is pressed again: browsers show a pad to the page only once a button
/// on it is pressed, and that press is not meant for the simulator.
pub fn poll(previous: &Tracking, pads: &[Pad]) -> (Tracking, Vec<Command>) {
    let pads: Vec<Pad> = pads.iter().map(standardise).collect();
    let pad = choose(previous.pad.as_ref().map(|pad| pad.index), &pads).cloned();
    let before = previous
        .pad
        .clone()
        .filter(|before| pad.as_ref().is_some_and(|pad| pad.index == before.index));
    let down = |pad: &Pad, index: usize| pad.buttons.get(index).is_some_and(|&b| b > PRESSED);
    let commands = match (&before, &pad) {
        (Some(before), Some(pad)) => BINDINGS
            .iter()
            .filter_map(|binding| match (binding.action, binding.pad) {
                (Action::Do(command), Some(PadInput::Button(index))) => {
                    (down(pad, index) && !down(before, index)).then_some(command)
                }
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    (Tracking { pad, before }, commands)
}

/// A pad's name without the ids browsers put around it. Chrome reports
/// "8BitDo Pro 2 (STANDARD GAMEPAD Vendor: 2dc8 Product: 6003)" and
/// Firefox "2dc8-6003-8BitDo Pro 2".
pub fn name(id: &str) -> &str {
    let is_id = |part: &str| part.len() == 4 && part.chars().all(|c| c.is_ascii_hexdigit());
    let mut parts = id.splitn(3, '-');
    let id = match (parts.next(), parts.next(), parts.next()) {
        (Some(vendor), Some(product), Some(rest)) if is_id(vendor) && is_id(product) => rest,
        _ => id,
    };
    let name = id.split_once(" (").map_or(id, |(name, _)| name).trim();
    if name.is_empty() { "gamepad" } else { name }
}

/// What the page says about the pad that flies: its name, and that its
/// layout is a guess if it is.
pub fn describe(pad: &Pad) -> String {
    let guessed = if pad.standard { "" } else { " · layout guessed" };
    format!("{}{guessed}", name(&pad.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pad in the standard layout with everything at rest.
    pub fn resting(index: u32) -> Pad {
        Pad {
            index,
            id: "Test Pad (STANDARD GAMEPAD Vendor: 2dc8 Product: 6003)".into(),
            standard: true,
            timestamp: 0.0,
            axes: vec![0.0; 4],
            buttons: vec![0.0; 17],
        }
    }

    fn with_axis(pad: Pad, axis: usize, value: f64) -> Pad {
        let mut pad = pad;
        pad.axes[axis] = value;
        pad
    }

    fn with_button(pad: Pad, button: usize, value: f64) -> Pad {
        let mut pad = pad;
        pad.buttons[button] = value;
        pad
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn a_stick_inside_its_deadzone_is_at_rest() {
        for value in [0.0, 0.05, -0.11, STICK_DEADZONE] {
            assert_eq!(stick(&with_axis(resting(0), 0, value), 0), 0.0);
        }
        // The deadzone is round: two small deflections can add up to none.
        let pad = with_axis(with_axis(resting(0), 0, 0.08), 1, 0.08);
        assert_eq!(stick(&pad, 0), 0.0);
    }

    #[test]
    fn travel_starts_from_zero_at_the_deadzone_and_reaches_the_end() {
        let just_out = stick(&with_axis(resting(0), 0, STICK_DEADZONE + 0.001), 0);
        assert!(just_out > 0.0 && just_out < 0.002, "{just_out}");
        assert!(close(stick(&with_axis(resting(0), 0, 1.0), 0), 1.0));
        assert!(close(stick(&with_axis(resting(0), 0, -1.0), 0), -1.0));
    }

    #[test]
    fn the_curve_is_gentle_at_the_centre_and_full_at_the_end() {
        assert_eq!(curve(0.0), 0.0);
        assert!(close(curve(1.0), 1.0));
        assert!(close(curve(0.5), 0.3875));
        let steps: Vec<f64> = (0..=100).map(|i| curve(i as f64 / 100.0)).collect();
        assert!(steps.windows(2).all(|pair| pair[1] > pair[0]));
        // Half the stick's travel past the deadzone, along one axis.
        let half = STICK_DEADZONE + (1.0 - STICK_DEADZONE) / 2.0;
        assert!(close(stick(&with_axis(resting(0), 1, half), 1), 0.3875));
        assert!(close(stick(&with_axis(resting(0), 1, -half), 1), -0.3875));
    }

    #[test]
    fn a_deflection_keeps_its_direction() {
        let pad = with_axis(with_axis(resting(0), 0, 0.3), 1, 0.4);
        assert!(close(stick(&pad, 0) / stick(&pad, 1), 0.75));
        // The corner of a square gate gives both axes their full travel.
        let corner = with_axis(with_axis(resting(0), 2, 1.0), 3, -1.0);
        assert_eq!((stick(&corner, 2), stick(&corner, 3)), (1.0, -1.0));
    }

    #[test]
    fn buttons_have_a_deadzone_too() {
        assert_eq!(button(&with_button(resting(0), 7, 0.1), 7), 0.0);
        assert!(close(button(&with_button(resting(0), 7, 0.56), 7), 0.5));
        assert_eq!(button(&with_button(resting(0), 7, 1.0), 7), 1.0);
        assert_eq!(button(&resting(0), 40), 0.0);
    }

    fn pause(pad: Pad, down: bool) -> Pad {
        with_button(pad, 9, if down { 1.0 } else { 0.0 })
    }

    #[test]
    fn a_command_fires_once_for_each_press() {
        let frames = [false, true, true, true, false, true, false];
        let mut tracking = Tracking::default();
        let mut fired = Vec::new();
        for down in frames {
            let (next, commands) = poll(&tracking, &[pause(resting(0), down)]);
            fired.push(commands);
            tracking = next;
        }
        let pause = vec![Command::TogglePause];
        assert_eq!(fired, [vec![], pause.clone(), vec![], vec![], vec![], pause, vec![]]);
    }

    #[test]
    fn the_press_that_wakes_a_pad_is_not_a_command() {
        let (tracking, commands) = poll(&Tracking::default(), &[pause(resting(0), true)]);
        assert!(commands.is_empty());
        let (tracking, commands) = poll(&tracking, &[pause(resting(0), true)]);
        assert!(commands.is_empty());
        let (tracking, _) = poll(&tracking, &[pause(resting(0), false)]);
        let (_, commands) = poll(&tracking, &[pause(resting(0), true)]);
        assert_eq!(commands, [Command::TogglePause]);
    }

    #[test]
    fn held_controls_are_not_commands() {
        // Brakes and throttle are read every frame, not fired.
        let (tracking, _) = poll(&Tracking::default(), &[resting(0)]);
        let pad = with_button(with_button(resting(0), 0, 1.0), 7, 1.0);
        assert!(poll(&tracking, &[pad]).1.is_empty());
    }

    #[test]
    fn the_pad_last_used_flies() {
        let moved = |index, timestamp| Pad { timestamp, ..with_axis(resting(index), 0, 0.8) };
        let index = |tracking: &Tracking| tracking.pad.as_ref().map(|pad| pad.index);

        // Nothing touched: the pad that changed last.
        let (tracking, _) = poll(&Tracking::default(), &[resting(0), Pad { timestamp: 5.0, ..resting(1) }]);
        assert_eq!(index(&tracking), Some(1));
        // Pad 0 is picked up and takes over.
        let (tracking, _) = poll(&tracking, &[moved(0, 9.0), resting(1)]);
        assert_eq!(index(&tracking), Some(0));
        assert_eq!(tracking.before, None);
        // Both in use: the one flying stays, whichever changed last.
        let (tracking, _) = poll(&tracking, &[moved(0, 9.0), moved(1, 20.0)]);
        assert_eq!(index(&tracking), Some(0));
        assert_eq!(tracking.before.as_ref().map(|pad| pad.index), Some(0));
        // Let go of, it stays until another is used.
        let (tracking, _) = poll(&tracking, &[resting(0), resting(1)]);
        assert_eq!(index(&tracking), Some(0));
        let (tracking, _) = poll(&tracking, &[resting(0), moved(1, 30.0)]);
        assert_eq!(index(&tracking), Some(1));
        // Unplugged: the other one, then none.
        let (tracking, _) = poll(&tracking, &[resting(0)]);
        assert_eq!(index(&tracking), Some(0));
        let (tracking, commands) = poll(&tracking, &[]);
        assert_eq!((tracking, commands), (Tracking::default(), vec![]));
    }

    #[test]
    fn a_recognised_pad_is_only_tidied() {
        let pad = Pad {
            axes: vec![0.5, f64::NAN, 3.0, -0.25],
            buttons: vec![1.0, f64::INFINITY, -2.0],
            ..resting(0)
        };
        let tidy = standardise(&pad);
        assert_eq!(tidy.axes, [0.5, 0.0, 1.0, -0.25]);
        assert_eq!(tidy.buttons, [1.0, 0.0, 0.0]);
        assert_eq!(standardise(&resting(3)), resting(3));
    }

    #[test]
    fn an_unrecognised_xbox_style_pad_is_rearranged() {
        // Left stick right, right stick left, right trigger half way,
        // left trigger at rest, d-pad up; back and start held.
        let raw = Pad {
            standard: false,
            axes: vec![0.9, 0.0, -1.0, -0.6, 0.0, 0.0, 0.0, -1.0],
            buttons: vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0],
            ..resting(0)
        };
        let pad = standardise(&raw);
        assert!(!pad.standard);
        assert_eq!(pad.axes, [0.9, 0.0, -0.6, 0.0]);
        assert_eq!((pad.buttons[6], pad.buttons[7]), (0.0, 0.5));
        assert_eq!(pad.buttons[12..16], [1.0, 0.0, 0.0, 0.0]);
        assert_eq!((pad.buttons[8], pad.buttons[9]), (1.0, 1.0));
        assert_eq!(describe(&pad), "Test Pad · layout guessed");
    }

    #[test]
    fn an_unrecognised_pad_with_few_axes_keeps_its_numbers() {
        let raw = Pad {
            standard: false,
            axes: vec![0.0, 0.7, 0.2, 0.0, 0.0, 1.0],
            buttons: vec![0.0, 1.0],
            ..resting(0)
        };
        let pad = standardise(&raw);
        assert_eq!(pad.axes, [0.0, 0.7, 0.2, 0.0]);
        assert_eq!(pad.buttons[1], 1.0);
        // The d-pad's axes: down.
        assert_eq!(pad.buttons[12..16], [0.0, 1.0, 0.0, 0.0]);
    }

    #[test]
    fn names_lose_their_ids() {
        assert_eq!(name("8BitDo Pro 2 (STANDARD GAMEPAD Vendor: 2dc8 Product: 6003)"), "8BitDo Pro 2");
        assert_eq!(name("2dc8-6003-8BitDo Pro 2"), "8BitDo Pro 2");
        assert_eq!(name("Xbox Wireless Controller"), "Xbox Wireless Controller");
        assert_eq!(name("Hori-Fighting Stick-mini"), "Hori-Fighting Stick-mini");
        assert_eq!(name(""), "gamepad");
        assert_eq!(describe(&resting(0)), "Test Pad");
    }
}
