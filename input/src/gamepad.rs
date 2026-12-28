//! Pads, which are gamepads, joysticks, the mouse and the touch controls:
//! from what the browser reports to what the simulator asks for.
//!
//! A `Pad` is a snapshot of one as the Gamepad API gives it. The
//! page takes one of every connected pad each frame; `poll` puts each in
//! the standard layout if its layout is known, picks the one in use and
//! finds the buttons that went down since the frame before.
//!
//! A pad's layout is known if the user set it up on the page
//! (`setup.rs`), if it is a joystick with a file (`device.rs`), if the
//! browser reports it in the standard layout, or if it is a gamepad with
//! a file, in that order. A pad whose layout
//! is not known does not fly: every guess is wrong for some pad, and
//! scrambled controls are worse than none. The page says so and offers
//! the setup.

use std::collections::HashMap;

use crate::device::{self, Kind, Own};
use crate::function::{self, Command, Duty, Function, active};
use crate::layout::{self, Layout, finite};
use crate::tuning::{self, Tuning, Tunings};

/// One gamepad at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pad {
    /// The browser's number for the pad, which it keeps while connected.
    pub index: u32,
    /// The browser's description of the pad: its name and USB ids.
    pub id: String,
    /// `Gamepad.mapping`: "standard" if the browser recognised the pad
    /// and reports it in the standard layout, and usually "" otherwise.
    pub mapping: String,
    /// When the pad's inputs last changed, ms, on the page's clock.
    pub timestamp: f64,
    /// -1..1; sticks are pairs, right and down positive. The fifth, on
    /// a joystick, is its twist, or pedals.
    pub axes: Vec<f64>,
    /// 0..1: how far each button is pressed. A switch reports 0 or 1.
    pub buttons: Vec<f64>,
    /// How its sticks and triggers are shaped: the default until `poll`
    /// gives the pad that flies its own (`tuning`).
    pub tuning: Tuning,
    /// What its controls are, and its throttle lever. Set by `poll`.
    pub own: Own,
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

/// A stick pushed within this angle of one of its axes, rad, is taken as
/// pushed along it: the other axis reads nothing. A thumb pulling a stick
/// back does not pull straight: its direction wanders a few degrees
/// either way, and on the left stick that sideways part is a roll force
/// (the stick is the pilot's force, `sim::controls`). A hand on a real
/// stick does the same, and the stick's breakout, the force it takes to
/// move it off centre at all, keeps so small a force from rolling the
/// aircraft: about 2 lbf in roll on the light aircraft NASA TN D-3726
/// measured. The simulation has no breakout (README, "What is still
/// simplified"), so with the direction taken as it came, a pull in a
/// steep turn rocked the wings in time with the thumb.
///
/// 7 degrees, estimated: half the stick's travel, the pull of a 4 to 5 g
/// turn in the PC-21, 7 degrees off straight back is 1.8 lbf sideways
/// (of 30 lbf at the stop), the breakout above; and it is about the
/// deadzone at rest seen from the gate (0.12 of the travel is 6.9
/// degrees there). `session/tests/high_g_turn.rs` flies it.
pub const ANGULAR_DEADZONE: f64 = 7.0 * std::f64::consts::PI / 180.0;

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
    curve_with(deflection, EXPO)
}

/// The response curve with `expo` parts cubic: `Tuning::curve`.
pub fn curve_with(deflection: f64, expo: f64) -> f64 {
    expo * deflection.powi(3) + (1.0 - expo) * deflection
}

/// A stick's position along one axis, -1..1, shaped: deadzone removed,
/// response curve applied.
///
/// The deadzone is a circle around the centre, not a band along each
/// axis, so how far the stick is pushed does not depend on its
/// direction. Its direction is kept too, except within
/// `ANGULAR_DEADZONE` of an axis, where it is taken as along the axis;
/// the directions between are spread over the whole quarter, so a
/// diagonal stays a diagonal and nothing jumps. For that the axis is
/// taken together with the other axis of its stick, which in the
/// standard layout is its neighbour: axes 0 and 1, 2 and 3.
pub fn stick(pad: &Pad, axis: usize) -> f64 {
    let at = |i: usize| pad.axes.get(i).copied().unwrap_or(0.0);
    let (along, across) = (at(axis), at(axis ^ 1));
    let deflection = along.hypot(across);
    let rest = rescale(deflection, pad.tuning.deadzone);
    if rest == 0.0 {
        return 0.0;
    }
    // A stick in a square gate reaches further than 1 in its corners;
    // there each axis is still allowed its full travel.
    let shaped = curve_with(rest.min(1.0), pad.tuning.curve) * rest.max(1.0);
    let snap = pad.tuning.snap.to_radians();
    (along.signum() * share(across.abs().atan2(along.abs()), snap) * shaped).clamp(-1.0, 1.0)
}

/// The share of a deflection an axis takes, 0 to 1, for a direction
/// `angle` from it, 0 to pi/2: the cosine of the direction with the
/// angular deadzone either end and what is between spread over the
/// quarter.
fn share(angle: f64, snap: f64) -> f64 {
    let quarter = std::f64::consts::FRAC_PI_2;
    let spread = (angle - snap) / (quarter - 2.0 * snap);
    if spread >= 1.0 { 0.0 } else { (spread.max(0.0) * quarter).cos() }
}

/// How far a button is pressed, 0..1, without its deadzone.
pub fn button(pad: &Pad, index: usize) -> f64 {
    let value = pad.buttons.get(index).copied().unwrap_or(0.0);
    rescale(value, pad.tuning.trigger).min(1.0)
}

/// The twist of a joystick's grip, or pedals, -1..1, right positive,
/// without its dead zone. About the middle it gives `TWIST_GAIN` of a
/// linear one, for small corrections with the travel of a wrist. The stops
/// are where they were.
pub fn twist(pad: &Pad) -> f64 {
    let value = function::YAW.axis.and_then(|axis| pad.axes.get(axis)).copied().unwrap_or(0.0);
    let x = rescale(value.abs(), pad.tuning.trigger).min(1.0);
    value.signum() * x * (TWIST_GAIN + (1.0 - TWIST_GAIN) * x * x)
}

/// A choice.
const TWIST_GAIN: f64 = 0.3;

/// An axis as the simulator takes it.
pub fn axis(pad: &Pad, axis: usize) -> f64 {
    if Some(axis) == function::YAW.axis { twist(pad) } else { stick(pad, axis) }
}

/// The buttons that have a function, by their numbers on the pad.
fn doing(pad: &Pad, function: Function) -> impl Iterator<Item = usize> + '_ {
    pad.own.buttons().iter().enumerate().filter(move |(_, c)| c.does.contains(&function)).map(|(i, _)| i)
}

/// How far the buttons for a function are pressed at a duty, 0..1.
pub fn value(pad: &Pad, duty: Duty, function: Function) -> f64 {
    let counts = |&i: &usize| active(&pad.own.buttons()[i].does, duty).any(|f| f == function);
    doing(pad, function).filter(counts).map(|i| button(pad, i)).fold(0.0, f64::max)
}

/// Whether a button for a function is down, whatever else it does.
pub fn held(pad: &Pad, function: Function) -> bool {
    doing(pad, function).any(|i| pad.buttons.get(i).is_some_and(|&v| v > PRESSED))
}

/// The same in a menu, where the hat of a joystick counts too while it is
/// an analogue one.
pub fn menu_held(pad: &Pad, function: Function) -> bool {
    let pushed = |axis: usize, way: f64| pad.own.kind == Kind::Joystick && pad.axes.get(axis).is_some_and(|v| v * way > PRESSED);
    held(pad, function)
        || match function {
            Function::Up => pushed(3, -1.0),
            Function::Down => pushed(3, 1.0),
            Function::Left => pushed(2, -1.0),
            Function::Right => pushed(2, 1.0),
            _ => false,
        }
}

/// The pad with the buttons for a function let go of.
pub fn without(pad: &mut Pad, function: Function) {
    let buttons: Vec<usize> = doing(pad, function).collect();
    for i in buttons {
        if let Some(value) = pad.buttons.get_mut(i) {
            *value = 0.0;
        }
    }
}

/// The layouts the user has set up, by the pad's id.
pub type Saved = HashMap<String, Layout>;

/// How a pad's layout is known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    /// The user set it up on the page.
    Saved,
    /// The browser reports the pad in the standard layout.
    Standard,
    /// It is a gamepad with a file.
    BuiltIn,
    /// It is a joystick (`device`).
    Joystick,
}

/// A pad in the standard layout and how that is known, or nothing for a
/// pad whose layout is not. Values that are not numbers become 0, and
/// the rest are held to their ranges.
pub fn standardise(pad: &Pad, saved: &Saved) -> Option<(Pad, Origin)> {
    let known = |origin, layout: &Layout| Some((layout::apply(layout, pad), origin));
    if let Some(layout) = saved.get(&pad.id) {
        known(Origin::Saved, layout)
    } else if let Some(device) = device::joystick_of(&pad.id) {
        Some((device::read(device, pad), Origin::Joystick))
    } else if pad.mapping == "standard" {
        let tidy = Pad {
            axes: pad.axes.iter().map(|&axis| finite(axis).clamp(-1.0, 1.0)).collect(),
            buttons: pad.buttons.iter().map(|&button| finite(button).clamp(0.0, 1.0)).collect(),
            ..pad.clone()
        };
        Some((tidy, Origin::Standard))
    } else {
        known(Origin::BuiltIn, device::layout_of(&pad.id)?)
    }
}

/// Whether anything on a standard-layout pad is held or deflected, or a
/// thumb is on the touch controls.
fn in_use(pad: &Pad) -> bool {
    pad.own.touched || (0..pad.axes.len()).any(|i| axis(pad, i) != 0.0) || pad.buttons.iter().any(|&b| b > PRESSED)
}

/// Which of the connected pads, all in the standard layout, flies: the
/// one most recently used. The current pad stays while it is in use or
/// nothing else is; a pad that is picked up takes over, the latest to
/// have changed if there are several. A mouse stays where it was put, so
/// that off centre and without a button held it does not count as in use
/// against another pad.
fn choose<'a>(current: Option<u32>, pads: &'a [Pad]) -> Option<&'a Pad> {
    let latest = |pads: &mut dyn Iterator<Item = &'a Pad>| {
        pads.fold(None, |best: Option<&Pad>, pad| match best {
            Some(best) if best.timestamp >= pad.timestamp => Some(best),
            _ => Some(pad),
        })
    };
    let current = pads.iter().find(|pad| Some(pad.index) == current);
    let holds = |pad: &&Pad| in_use(pad) && (pad.own.kind != Kind::Mouse || pad.buttons.iter().any(|&b| b > PRESSED));
    current
        .filter(holds)
        .or_else(|| latest(&mut pads.iter().filter(|pad| in_use(pad) && Some(pad.index) != current.map(|c| c.index))))
        .or(current.filter(|pad| in_use(pad)))
        .or(current)
        .or_else(|| latest(&mut pads.iter()))
}

/// The pad that flies, in the standard layout, now and a frame ago.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tracking {
    pub pad: Option<Pad>,
    /// The same pad a frame earlier; `None` in its first frame.
    pub before: Option<Pad>,
    /// How the layout of the pad that flies is known.
    pub origin: Option<Origin>,
    /// The ids of connected pads whose layout is not known.
    pub strangers: Vec<String>,
    /// Each lever connected, by its device's number, and where it was
    /// when one was last moved; the one moved last is the first.
    pub levers: Vec<(u32, f64)>,
}

/// Follows the pads from one frame to the next. `pads` are the connected
/// pads as the browser reports them, in any layout; a pad that was
/// unplugged is simply no longer among them. `saved` are the layouts the
/// user has set up.
///
/// The commands are those whose button went down since the frame before
/// on the same pad, once per press. A button already down when a pad is
/// first seen, or when it takes over from another, does nothing until it
/// is pressed again: browsers show a pad to the page only once a button
/// on it is pressed, and that press is not meant for the simulator.
pub fn poll(previous: &Tracking, pads: &[Pad], saved: &Saved) -> (Tracking, Vec<Command>) {
    poll_tuned(previous, pads, saved, &Tunings::new())
}

/// `poll`, each pad given its tuning by its id (`tuning::apply`): the
/// pad that flies, and the commands, are the pad as the simulator takes
/// it, its inverted axes turned round.
pub fn poll_tuned(previous: &Tracking, pads: &[Pad], saved: &Saved, tunings: &Tunings) -> (Tracking, Vec<Command>) {
    let known: Vec<(Pad, Origin)> = pads
        .iter()
        .filter_map(|pad| standardise(pad, saved))
        .map(|(pad, origin)| (tuning::apply(&pad, tuning::of(tunings, &pad.id)), origin))
        .collect();
    let strangers = pads
        .iter()
        .filter(|pad| standardise(pad, saved).is_none())
        .map(|pad| pad.id.clone())
        .collect();
    // A throttle is no pad to choose: it is added to the one that flies,
    // or stands for one where there is none.
    let (throttles, standard): (Vec<Pad>, Vec<Pad>) = known.iter().map(|(pad, _)| pad.clone()).partition(|pad| pad.own.is_throttle());
    let pad = choose(previous.pad.as_ref().map(|pad| pad.index), &standard).or(throttles.first()).cloned();
    let pad = pad.map(|pad| {
        let flies = pad.index;
        throttles.iter().filter(|t| t.index != flies).fold(pad, |pad, t| device::add(pad, t))
    });
    let levers = levers(&previous.levers, &known);
    let lever = levers.first().and_then(|(of, _)| known.iter().find(|(pad, _)| pad.index == *of));
    let pad = pad.map(|pad| match lever {
        Some((on, _)) => device::with_lever(pad, on),
        None => pad,
    });
    let origin = pad
        .as_ref()
        .and_then(|pad| known.iter().find(|(known, _)| known.index == pad.index))
        .map(|(_, origin)| *origin);
    // The touch controls' pad is no pad woken by a press meant for the
    // browser: a touch is meant for the simulator. Taking over, it is
    // taken to have been at rest a frame ago, so that its first tap
    // counts (`touch.rs`).
    let before = previous
        .pad
        .clone()
        // A throttle plugged in is as a pad first seen: what it holds
        // down is no press.
        .filter(|before| pad.as_ref().is_some_and(|pad| pad.index == before.index && parts(pad) == parts(before)))
        .or_else(|| {
            let other = |pad: &Pad| previous.pad.as_ref().is_some_and(|before| before.index != pad.index);
            pad.as_ref().filter(|pad| pad.id == crate::touch::ID && other(pad)).map(|pad| Pad {
                axes: vec![0.0; pad.axes.len()],
                buttons: vec![0.0; pad.buttons.len()],
                ..pad.clone()
            })
        });
    let next = Tracking { pad, before, origin, strangers, levers };
    let commands = commands(Duty::Flight, &next);
    (next, commands)
}

/// The levers of the pads connected, as `Tracking::levers` has them. One
/// that is moved takes over from the first; until one is, a throttle's
/// comes before a stick's.
fn levers(before: &[(u32, f64)], pads: &[(Pad, Origin)]) -> Vec<(u32, f64)> {
    let now: Vec<(u32, f64)> = pads.iter().filter_map(|(pad, _)| Some((pad.index, pad.own.lever?))).collect();
    let was = |of: u32| before.iter().position(|(b, _)| *b == of);
    let throttle = |of: u32| pads.iter().any(|(pad, _)| pad.index == of && pad.own.is_throttle());
    let first = now
        .iter()
        // The first follows its lever; another has to be moved.
        .find(|(of, at)| was(*of).is_some_and(|i| i > 0 && (before[i].1 - at).abs() > crate::lever::TAKES))
        .or_else(|| now.iter().find(|(of, _)| was(*of) == Some(0)))
        .or_else(|| now.iter().find(|(of, _)| throttle(*of)))
        .or(now.first());
    let Some(&first) = first else { return Vec::new() };
    let taken = was(first.0) != Some(0);
    let rest = now.iter().filter(|(of, _)| *of != first.0).map(|&(of, at)| (of, was(of).filter(|_| !taken).map_or(at, |i| before[i].1)));
    std::iter::once(first).chain(rest).collect()
}

/// The throttles that are part of a pad.
fn parts(pad: &Pad) -> &[u32] {
    &pad.own.parts
}

/// The commands whose button went down since the frame before, at a duty.
/// The Actions button's waits to see how long it is held: a short press
/// opens the list and a long one is the autopilot (`press`), which the
/// session works out (`session::actions::input`).
pub fn commands(duty: Duty, tracking: &Tracking) -> Vec<Command> {
    let (Some(before), Some(pad)) = (&tracking.before, &tracking.pad) else { return Vec::new() };
    let down = |pad: &Pad, index: usize| pad.buttons.get(index).is_some_and(|&b| b > PRESSED);
    pad.own
        .buttons()
        .iter()
        .enumerate()
        .filter(|(i, _)| down(pad, *i) && !down(before, *i))
        .flat_map(|(_, control)| active(&control.does, duty))
        .filter(|f| *f != Function::Actions)
        .filter_map(Function::command)
        .collect()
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

/// What the HUD says about the pads: the name of the one that flies and
/// where its layout is from if not from the browser, or, with no pad
/// flying, that there is one whose layout is not known and what to do.
pub fn describe(tracking: &Tracking) -> String {
    match (&tracking.pad, tracking.origin, tracking.strangers.first()) {
        (Some(pad), Some(Origin::Saved), _) => format!("{} · your layout", name(&pad.id)),
        (Some(pad), Some(Origin::BuiltIn), _) => format!("{} · built-in layout", name(&pad.id)),
        (Some(pad), _, _) => name(&pad.id).to_string(),
        (None, _, Some(stranger)) => format!("{}: layout unknown · M sets it up", name(stranger)),
        (None, _, None) => String::new(),
    }
}

/// Everything the browser reports of every pad, as text: for reading a
/// pad's layout back to someone who is not there to see it. It shows
/// the pads as they are, whatever is known of their layouts.
pub fn readout(pads: &[Pad], saved: &Saved) -> String {
    if pads.is_empty() {
        return "The simulator does not find a gamepad. Press a button on the gamepad.".into();
    }
    let pad = |pad: &Pad| {
        let layout = match standardise(pad, saved) {
            Some((_, Origin::Saved)) => "set up here",
            Some((_, Origin::Standard)) => "standard",
            Some((_, Origin::BuiltIn)) => "built in",
            Some((_, Origin::Joystick)) => "joystick",
            None => "unknown",
        };
        let axes: Vec<String> = pad.axes.iter().enumerate().map(|(i, value)| format!("{i}:{value:+.2}")).collect();
        let down: Vec<String> = pad
            .buttons
            .iter()
            .enumerate()
            .filter(|(_, value)| **value > 0.0)
            .map(|(i, value)| format!("{i} ({value:.2})"))
            .collect();
        let saved = saved
            .get(&pad.id)
            .and_then(|layout| serde_json::to_string(layout).ok())
            .map(|json| format!("\nsaved layout: {json}"))
            .unwrap_or_default();
        format!(
            "pad {}: {}\nmapping: \"{}\" · layout: {layout}\naxes ({}): {}\nbuttons down, of {}: {}{saved}",
            pad.index,
            pad.id,
            pad.mapping,
            pad.axes.len(),
            axes.join("  "),
            pad.buttons.len(),
            if down.is_empty() { "none".into() } else { down.join("  ") },
        )
    };
    pads.iter().map(pad).collect::<Vec<_>>().join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pad in the standard layout with everything at rest.
    pub fn resting(index: u32) -> Pad {
        Pad {
            index,
            id: "Test Pad (STANDARD GAMEPAD Vendor: 2dc8 Product: 6003)".into(),
            mapping: "standard".into(),
            timestamp: 0.0,
            axes: vec![0.0; 4],
            buttons: vec![0.0; 17],
            tuning: Tuning::default(),
            own: Own::default(),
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
    fn a_deflection_keeps_its_direction_away_from_the_axes() {
        // A diagonal stays one.
        let pad = with_axis(with_axis(resting(0), 0, 0.5), 1, -0.5);
        assert!(close(stick(&pad, 0), -stick(&pad, 1)));
        // Between, the direction is spread: 30 degrees off the axis is
        // (30 - 7) / (90 - 14) of the quarter.
        let (sin, cos) = 30f64.to_radians().sin_cos();
        let pad = with_axis(with_axis(resting(0), 0, sin), 1, cos);
        let spread = (23.0 / 76.0 * 90f64).to_radians();
        assert!(close(stick(&pad, 0) / stick(&pad, 1), spread.tan()));
        // The corner of a square gate gives both axes their full travel.
        let corner = with_axis(with_axis(resting(0), 2, 1.0), 3, -1.0);
        assert_eq!((stick(&corner, 2), stick(&corner, 3)), (1.0, -1.0));
    }

    #[test]
    fn a_thumb_a_few_degrees_off_an_axis_pushes_along_it() {
        // Pulled to the gate, 6 degrees to the right of straight back.
        let (sin, cos) = 6f64.to_radians().sin_cos();
        let pad = with_axis(with_axis(resting(0), 0, sin), 1, cos);
        assert_eq!(stick(&pad, 0), 0.0);
        assert!(close(stick(&pad, 1), 1.0));
        // Past the angular deadzone the sideways part grows from nothing.
        let (sin, cos) = 8f64.to_radians().sin_cos();
        let pad = with_axis(with_axis(resting(0), 0, sin), 1, cos);
        assert!(stick(&pad, 0) > 0.0 && stick(&pad, 0) < 0.03, "{}", stick(&pad, 0));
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
            let (next, commands) = poll(&tracking, &[pause(resting(0), down)], &Saved::new());
            fired.push(commands);
            tracking = next;
        }
        let pause = vec![Command::TogglePause];
        assert_eq!(fired, [vec![], pause.clone(), vec![], vec![], vec![], pause, vec![]]);
    }

    #[test]
    fn the_press_that_wakes_a_pad_is_not_a_command() {
        let (tracking, commands) = poll(&Tracking::default(), &[pause(resting(0), true)], &Saved::new());
        assert!(commands.is_empty());
        let (tracking, commands) = poll(&tracking, &[pause(resting(0), true)], &Saved::new());
        assert!(commands.is_empty());
        let (tracking, _) = poll(&tracking, &[pause(resting(0), false)], &Saved::new());
        let (_, commands) = poll(&tracking, &[pause(resting(0), true)], &Saved::new());
        assert_eq!(commands, [Command::TogglePause]);
    }

    #[test]
    fn held_controls_are_not_commands() {
        // Brakes and throttle are read every frame, not fired.
        let (tracking, _) = poll(&Tracking::default(), &[resting(0)], &Saved::new());
        let pad = with_button(with_button(resting(0), 0, 1.0), 7, 1.0);
        assert!(poll(&tracking, &[pad], &Saved::new()).1.is_empty());
    }

    #[test]
    fn the_pad_last_used_flies() {
        let moved = |index, timestamp| Pad { timestamp, ..with_axis(resting(index), 0, 0.8) };
        let index = |tracking: &Tracking| tracking.pad.as_ref().map(|pad| pad.index);

        // Nothing touched: the pad that changed last.
        let (tracking, _) = poll(&Tracking::default(), &[resting(0), Pad { timestamp: 5.0, ..resting(1) }], &Saved::new());
        assert_eq!(index(&tracking), Some(1));
        // Pad 0 is picked up and takes over.
        let (tracking, _) = poll(&tracking, &[moved(0, 9.0), resting(1)], &Saved::new());
        assert_eq!(index(&tracking), Some(0));
        assert_eq!(tracking.before, None);
        // Both in use: the one flying stays, whichever changed last.
        let (tracking, _) = poll(&tracking, &[moved(0, 9.0), moved(1, 20.0)], &Saved::new());
        assert_eq!(index(&tracking), Some(0));
        assert_eq!(tracking.before.as_ref().map(|pad| pad.index), Some(0));
        // Let go of, it stays until another is used.
        let (tracking, _) = poll(&tracking, &[resting(0), resting(1)], &Saved::new());
        assert_eq!(index(&tracking), Some(0));
        let (tracking, _) = poll(&tracking, &[resting(0), moved(1, 30.0)], &Saved::new());
        assert_eq!(index(&tracking), Some(1));
        // Unplugged: the other one, then none.
        let (tracking, _) = poll(&tracking, &[resting(0)], &Saved::new());
        assert_eq!(index(&tracking), Some(0));
        let (tracking, commands) = poll(&tracking, &[], &Saved::new());
        assert_eq!((tracking, commands), (Tracking::default(), vec![]));
    }

    #[test]
    fn a_tap_on_the_touch_pad_counts_when_it_takes_over_from_an_idle_pad() {
        let touch = |buttons: &[(usize, f64)]| {
            let mut pad = Pad { index: 1 << 20, id: crate::touch::ID.into(), timestamp: 50.0, ..resting(0) };
            for &(b, v) in buttons {
                pad.buttons[b] = v;
            }
            pad
        };
        // A gamepad connected and flying, idle; the touch pad at rest.
        let (tracking, _) = poll(&Tracking::default(), &[resting(0)], &Saved::new());
        let (tracking, _) = poll(&tracking, &[resting(0)], &Saved::new());
        assert_eq!(tracking.pad.as_ref().map(|p| p.index), Some(0));
        // A tap on VIEW: the touch pad takes over, and the tap is the camera.
        let (tracking, commands) = poll(&tracking, &[resting(0), touch(&[(3, 1.0)])], &Saved::new());
        assert_eq!(tracking.pad.as_ref().map(|p| p.id.as_str()), Some(crate::touch::ID));
        assert_eq!(commands, vec![Command::ToggleCamera]);
        // A real pad taking over still swallows its waking press.
        let (tracking, _) = poll(&tracking, &[resting(0), touch(&[])], &Saved::new());
        let (_, commands) = poll(&tracking, &[Pad { timestamp: 90.0, ..with_button(resting(0), 3, 1.0) }, touch(&[])], &Saved::new());
        assert!(commands.is_empty());
    }

    /// A thumb that has just landed deflects nothing yet, and one on the
    /// throttle or the sky never does.
    #[test]
    fn a_thumb_on_the_touch_controls_takes_over_from_an_idle_pad() {
        use crate::touch::{Finger, Role, Touch};
        for role in [Role::Stick { from: (90.0, 300.0) }, Role::Throttle { from: 0.0, y: 300.0 }, Role::Look { last: (90.0, 300.0) }] {
            let (tracking, _) = poll(&Tracking::default(), &[resting(0)], &Saved::new());
            let thumb = Touch { fingers: vec![Finger { id: 1, role, at: (90.0, 300.0), seen: false }], ..Touch::default() };
            let (_, pad, _) = crate::touch::sample(&thumb, &crate::touch::Layout::new(800.0, 400.0, Default::default(), crate::touch::Mode::Flight), false, 1 << 20, 50.0);
            let (tracking, _) = poll(&tracking, &[resting(0), pad], &Saved::new());
            assert_eq!(tracking.pad.as_ref().map(|p| p.id.as_str()), Some(crate::touch::ID), "{role:?}");
        }
    }

    /// A mouse off centre stays there: it is not in use for that.
    #[test]
    fn a_pad_takes_over_from_a_mouse_left_off_centre() {
        let stick = |held: bool| {
            let mut mouse = crate::mouse::moved(&crate::mouse::captured(&Default::default(), 0.0), &Default::default(), 0.0, 200.0, false, 1.0);
            if held {
                mouse = crate::mouse::pressed(&mouse, 0, Duty::Combat, 2.0);
            }
            crate::mouse::sample(&mouse, &Default::default(), 9).1.expect("a mouse that flies")
        };
        let index = |tracking: &Tracking| tracking.pad.as_ref().map(|pad| pad.index);
        let pushed = Pad { timestamp: 9.0, ..with_axis(resting(0), 0, 0.8) };
        let (tracking, _) = poll(&Tracking::default(), &[resting(0), stick(false)], &Saved::new());
        assert_eq!(index(&tracking), Some(9), "the mouse flies");
        let (held, _) = poll(&tracking, &[resting(0), stick(false)], &Saved::new());
        assert_eq!(index(&held), Some(9), "and goes on with the pad idle");
        let (firing, _) = poll(&tracking, &[pushed.clone(), stick(true)], &Saved::new());
        assert_eq!(index(&firing), Some(9), "and with a button of it held");
        let (tracking, _) = poll(&tracking, &[pushed, stick(false)], &Saved::new());
        assert_eq!(index(&tracking), Some(0), "the pad picked up flies");
    }

    #[test]
    fn a_recognised_pad_is_only_tidied() {
        let pad = Pad {
            axes: vec![0.5, f64::NAN, 3.0, -0.25],
            buttons: vec![1.0, f64::INFINITY, -2.0],
            ..resting(0)
        };
        let (tidy, origin) = standardise(&pad, &Saved::new()).expect("a standard pad");
        assert_eq!(tidy.axes, [0.5, 0.0, 1.0, -0.25]);
        assert_eq!(tidy.buttons, [1.0, 0.0, 0.0]);
        assert_eq!(origin, Origin::Standard);
        assert_eq!(standardise(&resting(3), &Saved::new()), Some((resting(3), Origin::Standard)));
    }

    /// A pad the browser does not know, with its left stick on axes 2
    /// and 3 and start on button 0; and the layout that says so.
    fn stranger(index: u32) -> Pad {
        Pad {
            id: "Odd Pad (Vendor: 1234 Product: abcd)".into(),
            mapping: String::new(),
            axes: vec![0.0; 6],
            buttons: vec![0.0; 12],
            ..resting(index)
        }
    }

    fn odd_layout() -> Saved {
        use crate::layout::{Source, Stick};
        let mut buttons = vec![None; 17];
        buttons[9] = Some(Source::Button(0));
        let stick = |axis| Some(Stick { axis, invert: false });
        Saved::from([(stranger(0).id, Layout { axes: vec![stick(2), stick(3)], buttons })])
    }

    #[test]
    fn a_pad_of_unknown_layout_does_not_fly() {
        // However hard it is stirred.
        let stirred = Pad { axes: vec![1.0; 6], buttons: vec![1.0; 12], ..stranger(0) };
        let (tracking, commands) = poll(&Tracking::default(), &[stirred.clone()], &Saved::new());
        let (tracking, more) = poll(&tracking, &[stranger(0)], &Saved::new());
        let (tracking, again) = poll(&tracking, &[stirred.clone()], &Saved::new());
        assert_eq!(tracking.pad, None);
        assert!(commands.is_empty() && more.is_empty() && again.is_empty());
        assert_eq!(describe(&tracking), "Odd Pad: layout unknown · M sets it up");
        // A pad that is known flies beside it, and the HUD is about that one.
        let (tracking, _) = poll(&tracking, &[stirred, resting(1)], &Saved::new());
        assert_eq!(tracking.pad.as_ref().map(|pad| pad.index), Some(1));
        assert_eq!(tracking.strangers, [stranger(0).id]);
        assert_eq!(describe(&tracking), "Test Pad");
    }

    #[test]
    fn a_saved_layout_makes_a_pad_fly() {
        let saved = odd_layout();
        let (tracking, _) = poll(&Tracking::default(), &[stranger(0)], &saved);
        assert_eq!(tracking.origin, Some(Origin::Saved));
        assert!(tracking.strangers.is_empty());
        assert_eq!(describe(&tracking), "Odd Pad · your layout");
        // Its axis 3 is the left stick's second, its button 0 is start.
        let mut moved = stranger(0);
        (moved.axes[3], moved.buttons[0]) = (1.0, 1.0);
        let (tracking, commands) = poll(&tracking, &[moved], &saved);
        let pad = tracking.pad.expect("a pad");
        assert_eq!(pad.axes, [0.0, 1.0]);
        assert_eq!(commands, [Command::TogglePause]);
    }

    #[test]
    fn a_saved_layout_goes_before_the_browsers() {
        let saved = Saved::from([(resting(0).id, odd_layout().remove(&stranger(0).id).expect("a layout"))]);
        let mut pad = resting(0);
        pad.axes[2] = 0.75;
        let (pad, origin) = standardise(&pad, &saved).expect("a layout");
        assert_eq!((pad.axes[0], origin), (0.75, Origin::Saved));
    }

    #[test]
    fn the_readout_shows_a_pad_as_the_browser_reports_it() {
        let mut pad = stranger(1);
        (pad.axes[1], pad.axes[5]) = (-1.0, 0.126);
        (pad.buttons[8], pad.buttons[11]) = (1.0, 0.5);
        assert_eq!(
            readout(&[pad.clone()], &Saved::new()),
            "pad 1: Odd Pad (Vendor: 1234 Product: abcd)\n\
             mapping: \"\" · layout: unknown\n\
             axes (6): 0:+0.00  1:-1.00  2:+0.00  3:+0.00  4:+0.00  5:+0.13\n\
             buttons down, of 12: 8 (1.00)  11 (0.50)"
        );
        let text = readout(&[pad, resting(0)], &odd_layout());
        assert!(text.contains("layout: set up here"), "{text}");
        assert!(text.contains("saved layout: {\"axes\":[{\"axis\":2,\"invert\":false}"), "{text}");
        assert!(text.contains("mapping: \"standard\" · layout: standard\n"), "{text}");
        assert!(text.contains("buttons down, of 17: none"), "{text}");
        assert!(readout(&[], &Saved::new()).starts_with("The simulator does not find a gamepad."));
    }

    #[test]
    fn names_lose_their_ids() {
        assert_eq!(name("8BitDo Pro 2 (STANDARD GAMEPAD Vendor: 2dc8 Product: 6003)"), "8BitDo Pro 2");
        assert_eq!(name("2dc8-6003-8BitDo Pro 2"), "8BitDo Pro 2");
        assert_eq!(name("Xbox Wireless Controller"), "Xbox Wireless Controller");
        assert_eq!(name("Hori-Fighting Stick-mini"), "Hori-Fighting Stick-mini");
        assert_eq!(name(""), "gamepad");
    }
}
