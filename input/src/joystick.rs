//! Joysticks: sticks and throttles that a hand holds, not a thumb.
//!
//! `MODELS` is the table of the ones we have read: what each axis and
//! button is, by the vendor, product and name of the device. `read`
//! gives such a device as a `Pad`: the standard layout where a control
//! means the same (the trigger is the bottom face button), and the
//! controls that a gamepad does not have after it, by the numbers below.
//! `BINDINGS` says what those do.
//!
//! A stick flies as any pad does: the one last used has control
//! (`gamepad::choose`). A throttle flies nothing by itself: its lever and
//! its buttons are added to whichever pad flies (`add`).
//!
//! The numbers of a device's axes and buttons are Linux's, in the order
//! of its event codes: X, Y, Z, RX, RY, RZ, THROTTLE, RUDDER, then the
//! hat's two. Chrome on Linux has the same order, but only the first 32
//! buttons. The native program reads the device itself
//! (`native/src/sticks.rs`).

use crate::bindings::{Action, Command, PadInput};
use crate::gamepad::{PRESSED, Pad};
use crate::layout::finite;
use crate::tuning::Tuning;

/// The twist of the grip, or pedals: the axis after the standard four,
/// right positive.
pub const TWIST: usize = 4;

/// Buttons past the standard layout's 17.
pub const HAT_UP: usize = 17;
pub const HAT_DOWN: usize = 18;
pub const HAT_LEFT: usize = 19;
pub const HAT_RIGHT: usize = 20;
pub const TRIM_DOWN: usize = 21;
pub const TRIM_UP: usize = 22;
pub const FLAPS_UP: usize = 23;
pub const FLAPS_DOWN: usize = 24;
pub const GEAR: usize = 25;
pub const AIRBRAKE: usize = 26;
pub const ROLL_LEFT: usize = 27;
pub const ROLL_RIGHT: usize = 28;
/// A lever with a place for each: gear up and down, airbrake out and in.
pub const GEAR_UP: usize = 29;
pub const GEAR_DOWN: usize = 30;
pub const AIRBRAKE_OUT: usize = 31;
pub const AIRBRAKE_IN: usize = 32;
/// How many there are in all.
pub const BUTTONS: usize = 33;

/// The names of the axes and the lever in `Hand::names`.
pub const STICK: usize = 100;
pub const TWIST_NAME: usize = 101;
pub const LEVER: usize = 102;

/// The trigger, and the buttons a stick shares with a gamepad.
const TRIGGER: usize = 0;
const BACK: usize = 1;
const ACTIONS: usize = 2;
const CAMERA: usize = 3;
const PAUSE: usize = 9;
const LEVEL: usize = 10;
const CENTRE: usize = 11;

/// What the controls past the standard layout do.
pub const BINDINGS: &[(Action, PadInput)] = &[
    (Action::Yaw, PadInput::Axis(TWIST)),
    (Action::LookYaw, PadInput::Buttons { positive: HAT_RIGHT, negative: HAT_LEFT }),
    (Action::LookPitch, PadInput::Buttons { positive: HAT_DOWN, negative: HAT_UP }),
    (Action::Trim, PadInput::Buttons { positive: TRIM_UP, negative: TRIM_DOWN }),
    (Action::RollTrim, PadInput::Buttons { positive: ROLL_RIGHT, negative: ROLL_LEFT }),
    (Action::Do(Command::FlapsUp), PadInput::Button(FLAPS_UP)),
    (Action::Do(Command::FlapsDown), PadInput::Button(FLAPS_DOWN)),
    (Action::Do(Command::ToggleGear), PadInput::Button(GEAR)),
    (Action::Do(Command::ToggleAirbrake), PadInput::Button(AIRBRAKE)),
    (Action::Do(Command::SetGear { up: true }), PadInput::Button(GEAR_UP)),
    (Action::Do(Command::SetGear { up: false }), PadInput::Button(GEAR_DOWN)),
    (Action::Do(Command::SetAirbrake { out: true }), PadInput::Button(AIRBRAKE_OUT)),
    (Action::Do(Command::SetAirbrake { out: false }), PadInput::Button(AIRBRAKE_IN)),
];

/// The levers that do both ways of an action of `bindings::BINDINGS`,
/// for the help's words.
pub const LEVERS: &[(Action, PadInput)] = &[
    (Action::Do(Command::ToggleGear), PadInput::Buttons { positive: GEAR_DOWN, negative: GEAR_UP }),
    (Action::Do(Command::ToggleAirbrake), PadInput::Buttons { positive: AIRBRAKE_IN, negative: AIRBRAKE_OUT }),
];

/// How a hand's stick is shaped unless its pilot sets it otherwise. It
/// has a spring, a long travel and thousands of positions, so it needs
/// none of a thumb's help: no curve, no snap to an axis, and a dead zone
/// only as wide as the spring's play. `trigger` is the twist's: its
/// spring centres less well.
pub const TUNING: Tuning = Tuning {
    deadzone: 0.02,
    curve: 0.0,
    snap: 0.0,
    trigger: 0.05,
    look: 1.0,
    stick: crate::touch::STICK_TRAVEL,
    invert: crate::tuning::Invert { pitch: false, roll: false, yaw: false, throttle: false, look_x: false, look_y: false },
};

/// The ends of every axis: this much of its travel at each is the stop,
/// so that idle is idle and full is full. A stick against its stop reads
/// up to 0.4 % short of its range.
pub const STOP: f64 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Has the stick: it flies.
    Stick,
    /// Has levers and buttons only: added to the pad that flies.
    Throttle,
}

/// Where a button of ours is on the device.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    Button(usize),
    /// One way of a hat's axis: held past the half toward `way`.
    Axis(usize, f64),
}

/// An axis, and whether it counts the other way from ours.
pub type Axis = (usize, bool);

/// A device we know.
#[derive(Debug)]
pub struct Model {
    pub vendor: u16,
    pub products: &'static [u16],
    /// The device's name has this in it: one product id can be on
    /// several devices, as VKB's 012d is.
    pub named: &'static str,
    /// Its name as we write it.
    pub name: &'static str,
    pub role: Role,
    pub roll: Option<Axis>,
    pub pitch: Option<Axis>,
    pub twist: Option<Axis>,
    /// The view, right and down positive, where a control has it as two
    /// axes: beside the hat, or in its place.
    pub look: Option<[Axis; 2]>,
    /// The throttle's levers, forward positive. The one further forward
    /// counts: we have one throttle, and either lever opens it.
    pub levers: &'static [Axis],
    /// Each button of ours, where it is, and what it is called there. A
    /// button can be in several places.
    pub buttons: &'static [(usize, At, &'static str)],
}

/// Read from the devices themselves on SteamOS, 2026-12-23: the HID
/// report descriptor, and each control moved in turn
/// (`app/tests/sticks/`). The names of the controls are VKB's, as
/// MobiFlight's definitions of the same devices give them
/// (`Joysticks/vkbsim/vkbsim_gladiator_evo_r.joystick.json` and
/// `s_tecs_modern_throttle_standard_stem.joystick.json`,
/// https://github.com/MobiFlight/MobiFlight-Connector); its button `Id`
/// is ours plus one.
pub const MODELS: &[Model] = &[
    Model {
        vendor: 0x231d,
        // 012d is what the same stick called itself before it was set up.
        products: &[0x0200, 0x012d],
        named: "Gladiator EVO R",
        name: "VKB Gladiator EVO R",
        role: Role::Stick,
        roll: Some((0, false)),
        pitch: Some((1, false)),
        // It falls to the right.
        twist: Some((5, true)),
        // The hat A1, which a press turns into a small analogue stick
        // and back, in the grip itself: its up is its high end.
        look: Some([(3, false), (4, true)]),
        levers: &[(2, false)],
        buttons: &[
            (TRIGGER, At::Button(0), "TRIGGER"),
            (BACK, At::Button(2), "A2"),
            (CAMERA, At::Button(3), "B1"),
            (ACTIONS, At::Button(4), "D1"),
            (PAUSE, At::Button(28), "F3"),
            (HAT_UP, At::Axis(9, -1.0), "A1 ↑"),
            (HAT_DOWN, At::Axis(9, 1.0), "A1 ↓"),
            (HAT_LEFT, At::Axis(8, -1.0), "A1 ←"),
            (HAT_RIGHT, At::Axis(8, 1.0), "A1 →"),
            (CENTRE, At::Button(19), "C1"),
            (TRIM_DOWN, At::Button(5), "A3 ↑"),
            (TRIM_UP, At::Button(7), "A3 ↓"),
            (ROLL_RIGHT, At::Button(6), "A3 →"),
            (ROLL_LEFT, At::Button(8), "A3 ←"),
            (LEVEL, At::Button(9), "A3"),
            (FLAPS_UP, At::Button(10), "A4 ↑"),
            (FLAPS_DOWN, At::Button(12), "A4 ↓"),
            (AIRBRAKE, At::Button(11), "A4 →"),
            (GEAR, At::Button(13), "A4 ←"),
        ],
    },
    Model {
        vendor: 0x231d,
        products: &[0x012d],
        named: "TECS MODERN THROTTLE STANDARD STEM",
        name: "VKB STECS",
        role: Role::Throttle,
        roll: None,
        pitch: None,
        twist: None,
        look: None,
        // The right lever, and the left.
        levers: &[(0, false), (1, false)],
        buttons: &[
            (FLAPS_UP, At::Button(42), "SW1 ↑"),
            (FLAPS_DOWN, At::Button(44), "SW1 ↓"),
            (GEAR_UP, At::Button(56), "LEVER ↑"),
            (GEAR_DOWN, At::Button(57), "LEVER ↓"),
            (AIRBRAKE_OUT, At::Button(27), "BRK ↓"),
            (AIRBRAKE_IN, At::Button(26), "BRK ↑"),
            (TRIM_UP, At::Button(51), "EN1 →"),
            (TRIM_DOWN, At::Button(50), "EN1 ←"),
        ],
    },
];

/// A stick whose vendor and product we do not know, as the native
/// program reports one (`GENERIC`): only what the HID usages themselves
/// say, X and Y for the stick, Rz for its twist, the slider for a lever,
/// the hat, and the first button for the trigger.
pub const GENERIC: Model = Model {
    vendor: 0,
    products: &[],
    named: "",
    name: "",
    role: Role::Stick,
    roll: Some((0, false)),
    pitch: Some((1, false)),
    twist: Some((2, false)),
    look: None,
    levers: &[(3, true)],
    buttons: &[
        (TRIGGER, At::Button(0), "TRIGGER"),
        (BACK, At::Button(1), "BUTTON 2"),
        (ACTIONS, At::Button(2), "BUTTON 3"),
        (CAMERA, At::Button(3), "BUTTON 4"),
        (PAUSE, At::Button(4), "BUTTON 5"),
        (HAT_UP, At::Axis(5, -1.0), "HAT"),
        (HAT_DOWN, At::Axis(5, 1.0), "HAT"),
        (HAT_LEFT, At::Axis(4, -1.0), "HAT"),
        (HAT_RIGHT, At::Axis(4, 1.0), "HAT"),
    ],
};

/// `Pad::mapping` of a stick that has `GENERIC`'s order.
pub const GENERIC_MAPPING: &str = "joystick";

/// What a pad has of a joystick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hand {
    /// The throttle lever, 0 idle to 1 full; none if there is none, or
    /// it has not said where it is. In the pad that flies, the lever of
    /// all those connected that was moved last (`gamepad::poll`).
    pub lever: Option<f64>,
    /// The number of the device that lever is on.
    pub lever_of: u32,
    /// What each control is called, by our numbers.
    pub names: Vec<(usize, &'static str)>,
    /// The throttles added to the pad, by their numbers.
    pub parts: Vec<u32>,
}

impl Hand {
    pub fn name(&self, control: usize) -> Option<&'static str> {
        self.names.iter().find(|(c, _)| *c == control).map(|(_, name)| *name)
    }
}

/// The vendor and product in a pad's id, in either browser's way of
/// writing it.
pub fn ids(id: &str) -> Option<(u16, u16)> {
    let hex = |s: &str| u16::from_str_radix(s.get(..4)?, 16).ok();
    let after = |key: &str| id.split_once(key).and_then(|(_, rest)| hex(rest));
    if let Some(ids) = after("Vendor: ").zip(after("Product: ")) {
        return Some(ids);
    }
    let mut parts = id.splitn(3, '-');
    let ids = (parts.next()?, parts.next()?);
    (ids.0.len() == 4 && ids.1.len() == 4).then(|| hex(ids.0).zip(hex(ids.1)))?
}

/// The model of a device, by its ids and name.
pub fn model(vendor: u16, product: u16, name: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.vendor == vendor && m.products.contains(&product) && name.contains(m.named))
}

/// The model of a pad, by its id as a browser writes it.
pub fn of(pad: &Pad) -> Option<&'static Model> {
    if pad.mapping == GENERIC_MAPPING {
        return Some(&GENERIC);
    }
    known(&pad.id)
}

pub fn known(id: &str) -> Option<&'static Model> {
    ids(id).and_then(|(vendor, product)| model(vendor, product, id))
}

/// Whether a pad's id is a joystick's: it has `TUNING` for its default.
pub fn is(id: &str) -> bool {
    known(id).is_some() || id.ends_with(GENERIC_ID)
}

/// How the native program ends the id of a stick with `GENERIC`'s order.
pub const GENERIC_ID: &str = "(JOYSTICK)";

/// Whether a stick never has a button of the standard layout: starting
/// afresh is in the pause menu, where no stray press finds it.
pub fn missing(button: usize) -> bool {
    button == 8
}

/// A device of ours as a pad: `raw` is as reported.
pub fn read(model: &Model, raw: &Pad) -> Pad {
    let axis = |axis: Option<Axis>| {
        axis.map_or(0.0, |(i, turned)| {
            let v = finite(raw.axes.get(i).copied().unwrap_or(0.0)).clamp(-1.0, 1.0);
            if turned { -v } else { v }
        })
    };
    let pressed = |at: At| match at {
        At::Button(i) => finite(raw.buttons.get(i).copied().unwrap_or(0.0)) > PRESSED,
        At::Axis(i, way) => finite(raw.axes.get(i).copied().unwrap_or(0.0)) * way > PRESSED,
    };
    let mut buttons = vec![0.0; BUTTONS];
    for &(button, at, _) in model.buttons {
        if pressed(at) {
            buttons[button] = 1.0;
        }
    }
    let full = |a: Option<Axis>| (axis(a) / (1.0 - 2.0 * STOP)).clamp(-1.0, 1.0);
    // An axis at exactly 0 has not said where it is (`layout::pressed`):
    // the lever is not taken to be half open.
    let lever = model
        .levers
        .iter()
        .map(|&lever| axis(Some(lever)))
        .filter(|&v| v != 0.0)
        .reduce(f64::max)
        .map(|v| (((v + 1.0) / 2.0 - STOP) / (1.0 - 2.0 * STOP)).clamp(0.0, 1.0));
    let mut names: Vec<(usize, &'static str)> = Vec::new();
    if model.role == Role::Stick {
        names.push((STICK, "STICK"));
    }
    if model.twist.is_some() {
        names.push((TWIST_NAME, "TWIST"));
    }
    if !model.levers.is_empty() {
        names.push((LEVER, "THROTTLE"));
    }
    for &(button, _, name) in model.buttons {
        if !names.iter().any(|(b, _)| *b == button) {
            names.push((button, name));
        }
    }
    Pad {
        axes: vec![full(model.roll), full(model.pitch), full(model.look.map(|look| look[0])), full(model.look.map(|look| look[1])), full(model.twist)],
        buttons,
        hand: Some(Hand { lever, lever_of: raw.index, names, parts: Vec::new() }),
        ..raw.clone()
    }
}

/// The pad that flies with the lever that has the throttle, whichever
/// device it is on.
pub fn with_lever(mut pad: Pad, (of, at): (u32, f64)) -> Pad {
    let hand = pad.hand.get_or_insert_default();
    (hand.lever, hand.lever_of) = (Some(at), of);
    if hand.name(LEVER).is_none() {
        hand.names.push((LEVER, "THROTTLE"));
    }
    pad
}

/// The pad that flies with a throttle added: the throttle's buttons
/// beside the pad's.
pub fn add(pad: Pad, throttle: &Pad) -> Pad {
    let (mut pad, Some(extra)) = (pad, throttle.hand.as_ref()) else { return throttle.clone() };
    pad.buttons.resize(pad.buttons.len().max(throttle.buttons.len()), 0.0);
    for (button, other) in pad.buttons.iter_mut().zip(&throttle.buttons) {
        *button = button.max(*other);
    }
    let hand = pad.hand.get_or_insert_default();
    let new: Vec<_> = extra.names.iter().filter(|(c, _)| !hand.names.iter().any(|(h, _)| h == c)).copied().collect();
    hand.names.extend(new);
    hand.parts.push(throttle.index);
    pad
}
