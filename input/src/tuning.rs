//! How a pad's sticks and triggers are shaped, and which of its axes are
//! turned round: one `Tuning` per pad, by the pad's id (`Tunings`). The
//! default is the Standard preset. It needs nothing set.
//!
//! The pad that flies carries its tuning (`Pad::tuning`), put there by
//! `gamepad::poll`, which also turns round the axes the tuning inverts;
//! everything that reads the pad (`gamepad::stick`, `gamepad::button`,
//! the look, the throttle) then shapes with it. The touch controls and
//! the mouse are pads too, with ids of their own, so they are tuned the
//! same way.
//!
//! The page's address holds the tuning of the pad that flies
//! (`app/src/settings.rs`). A value at its default is not written:
//!
//! | Key | Value | Default |
//! |---|---|---|
//! | `stick` | dead zone %, curve %, snap °: `12,30,7`; or `relaxed`, `direct` | `12,30,7` |
//! | `trigger` | the triggers' dead zone, % | `12` |
//! | `look` | the look's speed, % | `100` |
//! | `touch` | the touch stick's travel, mm | `12` |
//! | `invert` | the axes turned round: `pitch,look-y`, of `pitch`, `roll`, `yaw`, `throttle`, `look-x`, `look-y` | none |

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::gamepad::Pad;

/// Which of a pad's controls work the other way round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Invert {
    pub pitch: bool,
    pub roll: bool,
    pub yaw: bool,
    pub throttle: bool,
    pub look_x: bool,
    pub look_y: bool,
}

impl Invert {
    /// Each axis, its name in the address, and where it is kept.
    pub const AXES: [&'static str; 6] = ["pitch", "roll", "yaw", "throttle", "look-x", "look-y"];

    pub fn get(&self, name: &str) -> Option<bool> {
        Some(match name {
            "pitch" => self.pitch,
            "roll" => self.roll,
            "yaw" => self.yaw,
            "throttle" => self.throttle,
            "look-x" => self.look_x,
            "look-y" => self.look_y,
            _ => return None,
        })
    }

    pub fn set(&mut self, name: &str, on: bool) -> bool {
        let field = match name {
            "pitch" => &mut self.pitch,
            "roll" => &mut self.roll,
            "yaw" => &mut self.yaw,
            "throttle" => &mut self.throttle,
            "look-x" => &mut self.look_x,
            "look-y" => &mut self.look_y,
            _ => return false,
        };
        *field = on;
        true
    }
}

/// How one pad is shaped. Stored as JSON, each field by its name; a
/// field left out has its default.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tuning {
    /// A stick within this distance of its centre, of a travel of 1, is
    /// at rest (`gamepad::STICK_DEADZONE`).
    pub deadzone: f64,
    /// How much of the stick's response is cubic, 0..1 (`gamepad::EXPO`).
    pub curve: f64,
    /// A stick within this angle of an axis is along it, degrees
    /// (`gamepad::ANGULAR_DEADZONE`).
    pub snap: f64,
    /// The triggers' dead zone, of their travel (`gamepad::TRIGGER_DEADZONE`).
    pub trigger: f64,
    /// The look's speed, 1 the default.
    pub look: f64,
    /// The touch stick's travel from centre to stop, mm
    /// (`touch::STICK_TRAVEL`): the touch controls' alone.
    pub stick: f64,
    pub invert: Invert,
}

impl Default for Tuning {
    fn default() -> Tuning {
        Preset::Standard.tuning()
    }
}

/// A feel: three numbers written into the stick's rows at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    /// A worn stick, a shaky thumb, a phone.
    Relaxed,
    /// The default.
    Standard,
    /// A good stick and a practised hand.
    Direct,
}

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::Relaxed, Preset::Standard, Preset::Direct];

    pub fn name(self) -> &'static str {
        match self {
            Preset::Relaxed => "relaxed",
            Preset::Standard => "standard",
            Preset::Direct => "direct",
        }
    }

    /// Dead zone, curve and snap.
    pub fn stick(self) -> (f64, f64, f64) {
        match self {
            Preset::Relaxed => (0.18, 0.5, 10.0),
            Preset::Standard => (crate::gamepad::STICK_DEADZONE, crate::gamepad::EXPO, 7.0),
            Preset::Direct => (0.06, 0.0, 3.0),
        }
    }

    pub fn tuning(self) -> Tuning {
        let (deadzone, curve, snap) = self.stick();
        Tuning { deadzone, curve, snap, trigger: crate::gamepad::TRIGGER_DEADZONE, look: 1.0, stick: crate::touch::STICK_TRAVEL, invert: Invert::default() }
    }
}

/// The ranges a player may set, and the step of each, as the rows show
/// them: dead zones and curve in hundredths, snap in degrees, look in
/// hundredths.
pub const DEADZONE: (f64, f64, f64) = (0.0, 0.3, 0.01);
pub const CURVE: (f64, f64, f64) = (0.0, 1.0, 0.05);
pub const SNAP: (f64, f64, f64) = (0.0, 15.0, 1.0);
pub const LOOK: (f64, f64, f64) = (0.25, 3.0, 0.25);
/// The touch stick's travel, mm.
pub const STICK: (f64, f64, f64) = (8.0, 18.0, 1.0);

impl Tuning {
    /// The preset whose numbers the stick has, if any.
    pub fn preset(&self) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| {
            let (d, c, s) = p.stick();
            near(self.deadzone, d) && near(self.curve, c) && near(self.snap, s)
        })
    }

    /// Writes a preset's numbers into the stick's; the rest stays.
    pub fn with_preset(self, preset: Preset) -> Tuning {
        let (deadzone, curve, snap) = preset.stick();
        Tuning { deadzone, curve, snap, ..self }
    }

    /// Held to the ranges; a number that is not one keeps the default.
    pub fn clamped(self) -> Tuning {
        let d = Tuning::default();
        let hold = |v: f64, (lo, hi, _): (f64, f64, f64), or: f64| if v.is_finite() { v.clamp(lo, hi) } else { or };
        Tuning {
            deadzone: hold(self.deadzone, DEADZONE, d.deadzone),
            curve: hold(self.curve, CURVE, d.curve),
            snap: hold(self.snap, SNAP, d.snap),
            trigger: hold(self.trigger, DEADZONE, d.trigger),
            look: hold(self.look, LOOK, d.look),
            stick: hold(self.stick, STICK, d.stick),
            invert: self.invert,
        }
    }

    /// `stick=` in the address: None at the default.
    pub fn print_stick(&self) -> Option<String> {
        let d = Tuning::default();
        if near(self.deadzone, d.deadzone) && near(self.curve, d.curve) && near(self.snap, d.snap) {
            return None;
        }
        Some(match self.preset() {
            Some(p) => p.name().to_string(),
            None => format!("{},{},{}", percent(self.deadzone), percent(self.curve), number(self.snap)),
        })
    }

    pub fn parse_stick(&mut self, value: &str) -> Result<(), String> {
        if let Some(p) = Preset::ALL.into_iter().find(|p| p.name() == value) {
            *self = self.with_preset(p);
            return Ok(());
        }
        let parts: Vec<&str> = value.split(',').collect();
        if parts.len() != 3 {
            return Err(format!("stick={value}: dead zone %, curve %, snap °, or a preset"));
        }
        let n = |s: &str| s.trim().parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("stick={value}: {s} is not a number"));
        let (d, c, s) = (n(parts[0])? / 100.0, n(parts[1])? / 100.0, n(parts[2])?);
        let within = |v: f64, (lo, hi, _): (f64, f64, f64)| v >= lo - 1e-9 && v <= hi + 1e-9;
        if !(within(d, DEADZONE) && within(c, CURVE) && within(s, SNAP)) {
            return Err(format!("stick={value}: out of range"));
        }
        (self.deadzone, self.curve, self.snap) = (d, c, s);
        Ok(())
    }

    pub fn print_trigger(&self) -> Option<String> {
        (!near(self.trigger, Tuning::default().trigger)).then(|| percent(self.trigger))
    }

    pub fn parse_trigger(&mut self, value: &str) -> Result<(), String> {
        let v = value.trim().parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| v / 100.0);
        match v {
            Some(v) if (DEADZONE.0..=DEADZONE.1 + 1e-9).contains(&v) => {
                self.trigger = v;
                Ok(())
            }
            _ => Err(format!("trigger={value}: a dead zone, 0 to 30 %")),
        }
    }

    /// `look=`: the look's speed.
    pub fn print_look(&self) -> Option<String> {
        (!near(self.look, 1.0)).then(|| percent(self.look))
    }

    pub fn parse_look(&mut self, value: &str) -> Result<(), String> {
        let v = value.trim().parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| v / 100.0);
        match v {
            Some(v) if v >= LOOK.0 - 1e-9 && v <= LOOK.1 + 1e-9 => {
                self.look = v;
                Ok(())
            }
            _ => Err(format!("look={value}: a speed, 25 to 300 %")),
        }
    }

    /// `touch=`: the touch stick's travel, mm.
    pub fn print_touch(&self) -> Option<String> {
        (!near(self.stick, Tuning::default().stick)).then(|| number(self.stick))
    }

    pub fn parse_touch(&mut self, value: &str) -> Result<(), String> {
        match value.trim().parse::<f64>().ok().filter(|v| v.is_finite()) {
            Some(v) if (STICK.0..=STICK.1).contains(&v) => {
                self.stick = v;
                Ok(())
            }
            _ => Err(format!("touch={value}: the stick's travel, 8 to 18 mm")),
        }
    }

    /// `invert=`: the axes turned round, in `Invert::AXES`' order.
    pub fn print_invert(&self) -> Option<String> {
        let names: Vec<&str> = Invert::AXES.into_iter().filter(|a| self.invert.get(a) == Some(true)).collect();
        (!names.is_empty()).then(|| names.join(","))
    }

    pub fn parse_invert(&mut self, value: &str) -> Result<(), String> {
        let mut invert = Invert::default();
        for name in value.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            if !invert.set(name, true) {
                return Err(format!("invert={value}: {name} is none of {}", Invert::AXES.join(", ")));
            }
        }
        self.invert = invert;
        Ok(())
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn number(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    if r == r.trunc() { format!("{}", r as i64) } else { format!("{r}") }
}

fn percent(v: f64) -> String {
    number(v * 100.0)
}

/// Each pad's tuning, by its id. A pad not in it has the default.
pub type Tunings = HashMap<String, Tuning>;

pub fn of(tunings: &Tunings, id: &str) -> Tuning {
    tunings.get(id).copied().unwrap_or_else(|| default_for(id))
}

/// The tuning a pad has until its pilot sets one: a joystick's own
/// (`joystick::TUNING`), or the Standard preset.
pub fn default_for(id: &str) -> Tuning {
    if crate::joystick::is(id) { crate::joystick::TUNING } else { Tuning::default() }
}

/// The pad as the simulator takes it: its tuning attached and the axes
/// it inverts turned round. In the standard layout: pitch is axis 1,
/// roll axis 0, the look axes 2 and 3; the rudder's two triggers (6, 7)
/// and the throttle's two bumpers (4, 5) swap. A joystick's twist and its
/// lever turn round too.
pub fn apply(pad: &Pad, tuning: Tuning) -> Pad {
    let mut out = Pad { tuning, ..pad.clone() };
    let i = tuning.invert;
    for (on, axis) in [(i.roll, 0), (i.pitch, 1), (i.look_x, 2), (i.look_y, 3), (i.yaw, crate::joystick::TWIST)] {
        if on {
            if let Some(a) = out.axes.get_mut(axis) {
                *a = -*a;
            }
        }
    }
    for (on, a, b) in [(i.yaw, 6, 7), (i.throttle, 4, 5)] {
        if on && out.buttons.len() > a.max(b) {
            out.buttons.swap(a, b);
        }
    }
    if let Some(hand) = out.hand.as_mut().filter(|_| i.throttle) {
        hand.lever = hand.lever.map(|lever| 1.0 - lever);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_is_the_standard_preset_and_prints_nothing() {
        let t = Tuning::default();
        assert_eq!(t.preset(), Some(Preset::Standard));
        assert_eq!((t.print_stick(), t.print_trigger(), t.print_look(), t.print_invert()), (None, None, None, None));
        assert_eq!(t.deadzone, 0.12);
        assert_eq!(t.curve, 0.3);
        assert_eq!(t.snap, 7.0);
        assert!((t.snap.to_radians() - crate::gamepad::ANGULAR_DEADZONE).abs() < 1e-15);
    }

    #[test]
    fn stored_as_json_and_read_back() {
        let mut t = Tuning::default().with_preset(Preset::Direct);
        t.invert.yaw = true;
        let json = serde_json::to_string(&t).unwrap();
        assert_eq!(serde_json::from_str::<Tuning>(&json).unwrap(), t);
        // A field left out has its default.
        assert_eq!(serde_json::from_str::<Tuning>(r#"{"curve":0.5}"#).unwrap(), Tuning { curve: 0.5, ..Tuning::default() });
    }

    #[test]
    fn a_preset_writes_the_numbers_and_keeps_the_rest() {
        let mut t = Tuning { trigger: 0.2, look: 1.5, ..Tuning::default() };
        t.invert.pitch = true;
        let r = t.with_preset(Preset::Relaxed);
        assert_eq!((r.deadzone, r.curve, r.snap), Preset::Relaxed.stick());
        assert_eq!((r.trigger, r.look, r.invert), (0.2, 1.5, t.invert));
        assert_eq!(r.preset(), Some(Preset::Relaxed));
        assert_eq!(r.print_stick().as_deref(), Some("relaxed"));
    }

    #[test]
    fn the_address_round_trips() {
        let mut t = Tuning::default();
        t.parse_stick("10,45,5").unwrap();
        t.parse_trigger("20").unwrap();
        t.parse_look("150").unwrap();
        t.parse_invert("look-y,pitch").unwrap();
        t.parse_touch("15").unwrap();
        assert_eq!(t.print_touch().as_deref(), Some("15"));
        assert!(Tuning::default().clone().parse_touch("30").is_err());
        assert_eq!(t.print_stick().as_deref(), Some("10,45,5"));
        assert_eq!(t.print_trigger().as_deref(), Some("20"));
        assert_eq!(t.print_look().as_deref(), Some("150"));
        assert_eq!(t.print_invert().as_deref(), Some("pitch,look-y"));
        let mut back = Tuning::default();
        back.parse_stick(&t.print_stick().unwrap()).unwrap();
        back.parse_trigger(&t.print_trigger().unwrap()).unwrap();
        back.parse_look(&t.print_look().unwrap()).unwrap();
        back.parse_invert(&t.print_invert().unwrap()).unwrap();
        back.parse_touch(&t.print_touch().unwrap()).unwrap();
        assert_eq!(back, t);
    }

    #[test]
    fn nonsense_is_refused_and_changes_nothing() {
        let mut t = Tuning::default();
        for bad in ["12,30", "a,b,c", "50,30,7", "12,30,90"] {
            assert!(t.parse_stick(bad).is_err(), "{bad}");
        }
        assert!(t.parse_trigger("99").is_err());
        assert!(t.parse_invert("pitch,sideways").is_err());
        assert!(t.parse_look("1000").is_err());
        assert_eq!(t, Tuning::default());
    }

    #[test]
    fn inversion_turns_each_axis_round() {
        let pad = Pad {
            axes: vec![0.1, 0.2, 0.3, 0.4],
            buttons: (0..17).map(|i| i as f64 / 16.0).collect(),
            ..Pad::default()
        };
        let all = Invert { pitch: true, roll: true, yaw: true, throttle: true, look_x: true, look_y: true };
        let out = apply(&pad, Tuning { invert: all, ..Tuning::default() });
        assert_eq!(out.axes, vec![-0.1, -0.2, -0.3, -0.4]);
        assert_eq!((out.buttons[4], out.buttons[5]), (pad.buttons[5], pad.buttons[4]));
        assert_eq!((out.buttons[6], out.buttons[7]), (pad.buttons[7], pad.buttons[6]));
        assert_eq!(out.buttons[0], pad.buttons[0]);
        let none = apply(&pad, Tuning::default());
        assert_eq!((none.axes, none.buttons), (pad.axes, pad.buttons));
    }
}
