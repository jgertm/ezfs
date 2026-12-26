//! Devices: a keyboard, a mouse, a gamepad, a joystick, and what each
//! control of one does. Each device is a file in `input/devices/`
//! (README, "Devices"), and nothing else in the program knows a model.
//!
//! `Device` is such a file. A pad that is connected (`gamepad::Pad`) has
//! its device's controls attached (`Own`): `read` puts a joystick's axes
//! in the order of `Pad::axes`, and its buttons in the order of its
//! controls. A gamepad has the standard layout's, `gamepad.json`.
//!
//! The numbers of a device's axes and buttons are the browser's Gamepad
//! API's. For a joystick on Linux they are in the order of the event
//! codes: X, Y, Z, RX, RY, RZ, THROTTLE, RUDDER, then the hat's two.
//! Chrome has the same order, but only the first 32 buttons. The native
//! program reads the device itself (`native/src/sticks.rs`).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::function::{Function, YAW};
use crate::gamepad::Pad;
use crate::layout::{Layout, finite};
use crate::tuning::Tuning;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Keyboard,
    Mouse,
    #[default]
    Gamepad,
    /// A stick, a throttle or pedals.
    Joystick,
}

/// Where a control is on its device.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(from = "String")]
pub enum At {
    /// `KeyboardEvent.code`, which names the physical key, or the
    /// character it types (`KeyboardEvent.key`), wherever it is.
    Key(String),
    /// `button 5`.
    Button(usize),
    /// `axis 2`, and `axis 2 reversed` where it counts the other way.
    Axis { axis: usize, reversed: bool },
    /// `axis 9 low`, `axis 9 high`: one way of an axis, as a button.
    Toward { axis: usize, way: f64 },
    /// `wheel`, toward the player, and `look wheel` while `look` is held.
    /// Away from the player it does the opposite.
    Wheel { look: bool },
}

impl From<String> for At {
    fn from(text: String) -> At {
        let words: Vec<&str> = text.split(' ').collect();
        let number = |word: &str| word.parse::<usize>().ok();
        let at = match words[..] {
            ["wheel"] => Some(At::Wheel { look: false }),
            ["look", "wheel"] => Some(At::Wheel { look: true }),
            ["button", n] => number(n).map(At::Button),
            ["axis", n] => number(n).map(|axis| At::Axis { axis, reversed: false }),
            ["axis", n, "reversed"] => number(n).map(|axis| At::Axis { axis, reversed: true }),
            ["axis", n, "low"] => number(n).map(|axis| At::Toward { axis, way: -1.0 }),
            ["axis", n, "high"] => number(n).map(|axis| At::Toward { axis, way: 1.0 }),
            _ => None,
        };
        at.unwrap_or(At::Key(text))
    }
}

/// One control of a device.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub at: At,
    /// What is printed on it, for the help and the menus. The ways of one
    /// control end in an arrow: `A3 ↑`, `A3 ↓`.
    #[serde(default)]
    pub name: String,
    pub does: Vec<Function>,
}

/// A device's file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub kind: Kind,
    pub name: String,
    /// Its USB ids, `231d:0200`, and what its name has in it: one id can
    /// be on several devices, as VKB's 012d is.
    #[serde(default)]
    pub ids: Vec<String>,
    #[serde(default)]
    pub named: String,
    /// In place of `ids`: what its id has in it, as one browser writes it.
    /// For a layout that is that browser's.
    #[serde(default)]
    pub id: String,
    /// Where the file's facts are from.
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub controls: Vec<Control>,
    /// The help's words for a function, where the names of its controls
    /// do not say it, or a menu has it.
    #[serde(default)]
    pub labels: BTreeMap<Function, String>,
    /// How its sticks are shaped unless its pilot sets it otherwise.
    #[serde(default)]
    pub tuning: Option<Tuning>,
    /// A gamepad that the browser does not report in the standard
    /// layout: where that layout's controls are (`layout`).
    #[serde(default)]
    pub layout: Option<Layout>,
}

impl Device {
    /// The controls that are buttons, in the file's order: a pad's
    /// `buttons` are in the same.
    pub fn buttons(&self) -> impl Iterator<Item = &Control> {
        self.controls.iter().filter(|c| matches!(c.at, At::Button(_) | At::Toward { .. }))
    }

    pub fn axes(&self) -> impl Iterator<Item = &Control> {
        self.controls.iter().filter(|c| matches!(c.at, At::Axis { .. }))
    }
}

/// Every device, from the files the build joins.
pub fn devices() -> &'static [Device] {
    static DEVICES: OnceLock<Vec<Device>> = OnceLock::new();
    DEVICES.get_or_init(|| serde_json::from_str(include_str!(env!("EZFS_DEVICES"))).expect("input/devices"))
}

/// The one of a kind that is no particular model.
fn any(kind: Kind) -> &'static Device {
    devices().iter().find(|d| d.kind == kind && d.ids.is_empty() && d.id.is_empty()).expect("a device of each kind")
}

pub fn keyboard() -> &'static Device {
    any(Kind::Keyboard)
}

pub fn mouse() -> &'static Device {
    any(Kind::Mouse)
}

pub fn gamepad() -> &'static Device {
    any(Kind::Gamepad)
}

/// The joystick with these USB ids and this name, if we have its file.
pub fn joystick(vendor: u16, product: u16, name: &str) -> Option<&'static Device> {
    let id = format!("{vendor:04x}:{product:04x}");
    devices().iter().find(|d| d.kind == Kind::Joystick && d.ids.contains(&id) && name.contains(&d.named))
}

/// How the native program ends the id of a joystick that has no file: its
/// axes are in the order of `joystick.json`.
pub const JOYSTICK_ID: &str = "(JOYSTICK)";

/// The vendor and product in a pad's id, in either browser's way of
/// writing it.
fn ids(id: &str) -> Option<(u16, u16)> {
    let hex = |s: &str| u16::from_str_radix(s.get(..4)?, 16).ok();
    let after = |key: &str| id.split_once(key).and_then(|(_, rest)| hex(rest));
    if let Some(ids) = after("Vendor: ").zip(after("Product: ")) {
        return Some(ids);
    }
    let mut parts = id.splitn(3, '-');
    let ids = (parts.next()?, parts.next()?);
    (ids.0.len() == 4 && ids.1.len() == 4).then(|| hex(ids.0).zip(hex(ids.1)))?
}

/// The joystick a pad is, by its id.
pub fn joystick_of(id: &str) -> Option<&'static Device> {
    ids(id)
        .and_then(|(vendor, product)| joystick(vendor, product, id))
        .or_else(|| id.ends_with(JOYSTICK_ID).then(|| any(Kind::Joystick)))
}

/// The layout of a gamepad that the browser does not know, by its id.
pub fn layout_of(id: &str) -> Option<&'static Layout> {
    devices().iter().find(|d| !d.id.is_empty() && id.contains(&d.id)).and_then(|d| d.layout.as_ref())
}

/// The tuning a pad has until its pilot sets one.
pub fn tuning_of(id: &str) -> Tuning {
    let joystick = joystick_of(id).map(|d| d.tuning.or(any(Kind::Joystick).tuning));
    joystick.flatten().unwrap_or_default()
}

/// What a pad has of its device.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Own {
    pub kind: Kind,
    /// What each of the pad's `buttons` is; none for a gamepad, whose
    /// are `gamepad.json`'s.
    pub buttons: Vec<&'static Control>,
    /// The axes it has: the names of the stick, the twist and the lever.
    pub axes: Vec<&'static Control>,
    /// The throttle lever, 0 idle to 1 full; none if there is none, or
    /// it has not said where it is. In the pad that flies, the lever of
    /// all those connected that was moved last (`gamepad::poll`).
    pub lever: Option<f64>,
    /// The number of the pad that lever is on.
    pub lever_of: u32,
    /// The throttles added to the pad, by their numbers.
    pub parts: Vec<u32>,
    /// On the touch controls: a thumb is on one of them, moved or not.
    pub touched: bool,
}

/// The first control with a function, of these.
pub fn doing<'a>(controls: impl IntoIterator<Item = &'a Control>, function: Function) -> Option<&'a Control> {
    controls.into_iter().find(|c| c.does.contains(&function))
}

impl Own {
    /// What its controls are, wherever they stand: all that the help shows.
    pub fn controls(&self) -> (Kind, &[&'static Control], &[&'static Control]) {
        (self.kind, &self.buttons, &self.axes)
    }

    /// What each of the pad's buttons is, a gamepad's too.
    pub fn buttons(&self) -> &[&'static Control] {
        static STANDARD: OnceLock<Vec<&'static Control>> = OnceLock::new();
        match self.kind {
            Kind::Gamepad if self.buttons.is_empty() => STANDARD.get_or_init(|| gamepad().buttons().collect()),
            _ => &self.buttons,
        }
    }

    /// Whether it is a joystick that flies: a throttle or pedals alone do
    /// not.
    pub fn is_stick(&self) -> bool {
        self.kind == Kind::Joystick && doing(self.axes.iter().copied(), Function::Pitch).is_some()
    }

    /// Whether it is a joystick without a stick: it is added to the pad
    /// that flies.
    pub fn is_throttle(&self) -> bool {
        self.kind == Kind::Joystick && !self.is_stick()
    }

    /// What the control for a function is called on it.
    pub fn name(&self, function: Function) -> Option<&'static str> {
        doing(self.axes.iter().chain(self.buttons()).copied(), function).map(|c| c.name.as_str())
    }
}

/// The ends of every axis of a joystick: this much of its travel at each
/// is the stop, so that idle is idle and full is full. A stick against
/// its stop reads up to 0.4 % short of its range.
const STOP: f64 = 0.01;

/// A joystick as a pad: `raw` is as reported.
pub fn read(device: &'static Device, raw: &Pad) -> Pad {
    let at = |i: usize| finite(raw.axes.get(i).copied().unwrap_or(0.0)).clamp(-1.0, 1.0);
    let value = |control: &Control| match control.at {
        At::Axis { axis, reversed } => if reversed { -at(axis) } else { at(axis) },
        At::Toward { axis, way } => (at(axis) * way).max(0.0),
        At::Button(i) => finite(raw.buttons.get(i).copied().unwrap_or(0.0)).clamp(0.0, 1.0),
        At::Key(_) | At::Wheel { .. } => 0.0,
    };
    let axis = |function: Function| {
        let value = device.axes().filter(|c| c.does.contains(&function)).map(value).sum::<f64>();
        (value / (1.0 - 2.0 * STOP)).clamp(-1.0, 1.0)
    };
    // Of several levers the one further forward counts: we have one
    // throttle, and either lever opens it. An axis at exactly 0 has not
    // said where it is (`layout::pressed`): the lever is not taken to be
    // half open.
    let lever = device
        .axes()
        .filter(|c| c.does.contains(&Function::Throttle))
        .map(value)
        .filter(|&v| v != 0.0)
        .reduce(f64::max)
        .map(|v| (((v + 1.0) / 2.0 - STOP) / (1.0 - 2.0 * STOP)).clamp(0.0, 1.0));
    Pad {
        axes: [Function::Roll, Function::Pitch, Function::LookX, Function::LookY, Function::Yaw].map(axis).to_vec(),
        buttons: device.buttons().map(value).collect(),
        own: Own { kind: Kind::Joystick, buttons: device.buttons().collect(), axes: device.axes().collect(), lever, lever_of: raw.index, ..Own::default() },
        ..raw.clone()
    }
}

/// The pad that flies with the lever that has the throttle, whichever
/// device it is on.
pub fn with_lever(mut pad: Pad, on: &Pad) -> Pad {
    (pad.own.lever, pad.own.lever_of) = (on.own.lever, on.index);
    if pad.own.name(Function::Throttle).is_none() {
        pad.own.axes.extend(doing(on.own.axes.iter().copied(), Function::Throttle));
    }
    pad
}

/// The pad that flies with a throttle added: the throttle's buttons after
/// the pad's.
pub fn add(mut pad: Pad, throttle: &Pad) -> Pad {
    let own = pad.own.buttons().to_vec();
    pad.buttons.resize(own.len(), 0.0);
    pad.buttons.extend(&throttle.buttons);
    pad.own.buttons = own.into_iter().chain(throttle.own.buttons.iter().copied()).collect();
    pad.own.parts.push(throttle.index);
    // A pad with no twist takes the pedals'.
    let yaw = YAW.axis.expect("an axis");
    if doing(pad.own.axes.iter().copied(), Function::Yaw).is_none() {
        if let Some(pedals) = doing(throttle.own.axes.iter().copied(), Function::Yaw) {
            pad.own.axes.push(pedals);
            pad.axes.resize(pad.axes.len().max(yaw + 1), 0.0);
            pad.axes[yaw] = throttle.axes.get(yaw).copied().unwrap_or(0.0);
        }
    }
    pad
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// What a file can get wrong and still be read.
    #[test]
    fn every_file_is_right() {
        for d in devices() {
            let name = if d.name.is_empty() { format!("{:?}", d.kind) } else { d.name.clone() };
            assert!(d.ids.iter().all(|id| ids(&id.replace(':', "-")).is_some()), "{name}: {:?}", d.ids);
            assert!(d.layout.is_some() != d.id.is_empty(), "{name}: an id and a layout go together");
            assert!(d.layout.is_some() != !d.controls.is_empty(), "{name}: controls, or a layout");
            assert!(d.source.len() > 20 || matches!(d.kind, Kind::Keyboard | Kind::Mouse), "{name}: where is it from?");
            let mut places = BTreeSet::new();
            for c in &d.controls {
                assert!(places.insert(format!("{:?}", c.at)), "{name}: {:?} is there twice", c.at);
                assert!(!c.name.is_empty(), "{name}: {:?} has no name", c.at);
                let fits = match d.kind {
                    Kind::Keyboard => matches!(c.at, At::Key(_)),
                    Kind::Mouse => matches!(c.at, At::Button(_) | At::Wheel { .. }),
                    Kind::Gamepad | Kind::Joystick => matches!(c.at, At::Button(_) | At::Axis { .. } | At::Toward { .. }),
                };
                assert!(fits, "{name}: no place {:?} on a {:?}", c.at, d.kind);
                for f in &c.does {
                    assert_eq!(f.is_axis(), matches!(c.at, At::Axis { .. }), "{name}: {:?} cannot do {f:?}", c.at);
                }
                // Two at once would both act.
                for duty in [crate::Duty::Flight, crate::Duty::Combat] {
                    let n = crate::function::active(&c.does, duty).filter(|f| !crate::function::MENU.contains(f)).count();
                    assert!(n <= 1, "{name}: {} does {n} things in {duty:?}", c.name);
                }
            }
        }
    }

    /// The numbers of the standard layout are the places of its buttons.
    #[test]
    fn the_gamepad_is_the_standard_layout() {
        let at: Vec<&At> = gamepad().buttons().map(|c| &c.at).collect();
        assert_eq!(at, (0..17).map(At::Button).collect::<Vec<_>>().iter().collect::<Vec<_>>());
        assert_eq!(gamepad().axes().map(|c| c.does[0]).collect::<Vec<_>>(), [Function::Roll, Function::Pitch, Function::LookX, Function::LookY]);
        assert_eq!(crate::function::PITCH.axis, Some(1));
    }

    #[test]
    fn a_device_is_found_in_either_browser_s_words() {
        for id in ["VKBsim Gladiator EVO R (Vendor: 231d Product: 0200)", "231d-0200-VKBsim Gladiator EVO R"] {
            assert_eq!(joystick_of(id).map(|d| d.name.as_str()), Some("VKB Gladiator EVO R"), "{id}");
        }
        // One id, two devices.
        assert_eq!(joystick(0x231d, 0x012d, "S-TECS MODERN THROTTLE STANDARD STEM").map(|d| d.name.as_str()), Some("VKB STECS"));
        assert_eq!(joystick(0x231d, 0x012d, "Something else").map(|d| d.name.as_str()), None);
        assert!(joystick_of("Some Stick (Vendor: 1234 Product: 5678) (JOYSTICK)").is_some());
        assert!(joystick_of("Xbox Wireless Controller (STANDARD GAMEPAD Vendor: 045e Product: 0b13)").is_none());
        assert!(layout_of("2dc8-301b-8BitDo Ultimate 2C Wireless Controller").is_some());
        assert!(layout_of("8BitDo Ultimate 2C Wireless (Vendor: 2dc8 Product: 301b)").is_none());
    }

    /// Any function goes on any button, and pedals steer a gamepad.
    #[test]
    fn a_file_is_all_that_a_new_device_needs() {
        let json = r#"{"kind":"joystick","name":"Pedals","controls":[
            {"at":"axis 2","name":"PEDALS","does":["yaw"]},{"at":"button 3","name":"P1","does":["autopilot"]}]}"#;
        let pedals: &'static Device = Box::leak(Box::new(serde_json::from_str(json).expect("a device")));
        let raw = Pad { index: 9, axes: vec![0.0, 0.0, -1.0], buttons: vec![0.0, 0.0, 0.0, 1.0], ..Pad::default() };
        let pedals = read(pedals, &raw);
        assert!(pedals.own.is_throttle());
        let pad = add(Pad { axes: vec![0.0; 4], buttons: vec![0.0; 17], ..Pad::default() }, &pedals);
        assert_eq!(crate::gamepad::twist(&pad), -1.0);
        assert!(crate::gamepad::held(&pad, Function::Autopilot));
        assert!(!crate::gamepad::held(&pad, Function::Actions));
        assert!(serde_json::from_str::<Device>(&json.replace("autopilot", "autopliot")).is_err());
    }
}
