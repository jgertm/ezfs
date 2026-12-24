//! What the controls page shows of the pad that flies, as plain data:
//! each stick and trigger as the pad reports it (raw) beside the value
//! the simulator takes from it (out), and the buttons held. The page
//! draws it (`app/src/readout.rs`); a test reads it.
//!
//! Raw is in the standard layout, before the pad's tuning; out is after
//! the dead zone, the curve, the snap and the inverted axes
//! (`tuning::apply`, `gamepad::stick`, `gamepad::button`).

use serde::Serialize;

use crate::gamepad::{self, Pad};
use crate::joystick;
use crate::tuning::{self, Tuning};

/// One stick: right and down positive, as the Gamepad API has them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Stick {
    pub raw: [f64; 2],
    pub out: [f64; 2],
}

/// One analogue trigger, 0..1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Trigger {
    pub raw: f64,
    pub out: f64,
}

/// What each control of the standard layout does, as the drawing of the
/// pad says it beside the control: left of the pad, then right. A stick
/// is `STICK_L` or `STICK_R`; the rest are buttons. `labels_follow_the_bindings`
/// holds these to `BINDINGS`.
pub const STICK_L: usize = 100;
pub const STICK_R: usize = 101;
pub const LEFT: [(usize, &str); 7] = [(6, "RUDDER ◄"), (4, "THROTTLE −"), (8, "RESTART"), (12, "TRIM"), (14, "FLAPS"), (STICK_L, "PITCH · ROLL"), (10, "LEVEL TRIM")];
pub const RIGHT: [(usize, &str); 8] = [(7, "RUDDER ►"), (5, "THROTTLE +"), (9, "PAUSE"), (3, "CAMERA"), (2, "ACTIONS"), (0, "BRAKES"), (STICK_R, "LOOK"), (11, "CENTRE VIEW")];

/// A value of -1..1 as the readout writes it: its sign, two decimals,
/// no leading zero: five characters always.
pub fn signed(v: f64) -> String {
    let s = format!("{:.2}", v.abs());
    let s = s.strip_prefix('0').unwrap_or(&s);
    let sign = if v.abs() < 0.005 { ' ' } else if v < 0.0 { '−' } else { '+' };
    format!("{sign}{s}")
}

/// A value of 0..1, as `signed` but with no sign.
pub fn unsigned(v: f64) -> String {
    let s = format!("{:.2}", v.clamp(0.0, 1.0));
    if s == "1.00" { s } else { s.strip_prefix('0').unwrap_or(&s).to_string() }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Readout {
    pub left: Stick,
    pub right: Stick,
    /// L2 and R2.
    pub triggers: [Trigger; 2],
    /// Each button of the standard layout, held or not, as the pad
    /// reports it.
    pub held: Vec<bool>,
    pub tuning: Tuning,
    /// A joystick's twist, as `Stick` has its two axes, and its lever,
    /// 0 idle to 1 full.
    pub twist: [f64; 2],
    pub lever: Option<f64>,
}

/// The controls of a joystick, as the drawing lists them: the ones that
/// are named together (`joystick`), and what they do.
pub const HAND: [(&[usize], &str); 14] = {
    use crate::joystick::*;
    [
        (&[TWIST_NAME], "RUDDER"),
        (&[LEVER], "THROTTLE"),
        (&[TRIM_DOWN, TRIM_UP], "TRIM"),
        (&[0], "BRAKES"),
        (&[ROLL_LEFT, ROLL_RIGHT], "ROLL TRIM"),
        (&[HAT_UP, HAT_DOWN], "LOOK"),
        (&[10], "LEVEL TRIM"),
        (&[11], "CENTRE VIEW"),
        (&[FLAPS_UP, FLAPS_DOWN], "FLAPS"),
        (&[3], "CAMERA"),
        (&[GEAR_UP, GEAR_DOWN, GEAR], "GEAR"),
        (&[2], "ACTIONS"),
        (&[AIRBRAKE_OUT, AIRBRAKE_IN, AIRBRAKE], "AIRBRAKE"),
        (&[9], "PAUSE"),
    ]
};

/// The readout of `pad`, the pad that flies, as `gamepad::poll_tuned`
/// gives it: its tuning attached and its inverted axes turned round.
pub fn of(pad: &Pad) -> Readout {
    // Turning the inverted axes round again gives the pad as reported.
    let raw = tuning::apply(pad, pad.tuning);
    let axis = |p: &Pad, i: usize| p.axes.get(i).copied().unwrap_or(0.0);
    let stick = |x: usize, y: usize| Stick {
        raw: [axis(&raw, x), axis(&raw, y)],
        out: [gamepad::stick(pad, x), gamepad::stick(pad, y)],
    };
    let trigger = |i: usize| Trigger { raw: raw.buttons.get(i).copied().unwrap_or(0.0), out: gamepad::button(pad, i) };
    // Yaw turned round swaps the triggers in the pad that flies: each
    // trigger's out is read where its value went.
    let (l, r) = if pad.tuning.invert.yaw { (7, 6) } else { (6, 7) };
    Readout {
        left: stick(0, 1),
        right: stick(2, 3),
        triggers: [Trigger { out: trigger(l).out, ..trigger(6) }, Trigger { out: trigger(r).out, ..trigger(7) }],
        held: (0..raw.buttons.len().max(17)).map(|i| raw.buttons.get(i).is_some_and(|&b| b > gamepad::PRESSED)).collect(),
        tuning: pad.tuning,
        twist: [axis(&raw, joystick::TWIST), gamepad::twist(pad)],
        lever: pad.hand.as_ref().and_then(|hand| hand.lever),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(axes: [f64; 4], buttons: &[(usize, f64)], tuning: Tuning) -> Pad {
        let mut p = Pad { mapping: "standard".into(), axes: axes.to_vec(), buttons: vec![0.0; 17], ..Pad::default() };
        for &(b, v) in buttons {
            p.buttons[b] = v;
        }
        // As poll gives it.
        tuning::apply(&p, tuning)
    }

    #[test]
    fn raw_beside_shaped() {
        let r = of(&pad([0.35, 0.6, 0.0, 0.05], &[(7, 0.5), (0, 1.0)], Tuning::default()));
        assert_eq!(r.left.raw, [0.35, 0.6]);
        assert!(r.left.out[1] > 0.0 && r.left.out[1] < 0.6, "{:?}", r.left);
        // Inside the dead zone: nothing out.
        assert_eq!(r.right.raw, [0.0, 0.05]);
        assert_eq!(r.right.out, [0.0, 0.0]);
        assert_eq!(r.triggers[1].raw, 0.5);
        assert!((r.triggers[1].out - (0.5 - 0.12) / 0.88).abs() < 1e-12);
        assert!(r.held[0] && !r.held[1]);
    }

    #[test]
    fn inverted_axes_show_raw_as_reported_and_out_turned_round() {
        let mut t = Tuning::default();
        t.invert.pitch = true;
        t.invert.yaw = true;
        let r = of(&pad([0.0, 0.6, 0.0, 0.0], &[(7, 0.5)], t));
        assert_eq!(r.left.raw, [0.0, 0.6]);
        assert!(r.left.out[1] < 0.0);
        // R2 as pressed, shaped; it now yaws left, which the controls show.
        assert_eq!(r.triggers[1].raw, 0.5);
        assert!((r.triggers[1].out - (0.5 - 0.12) / 0.88).abs() < 1e-12);
        assert_eq!(r.triggers[0].out, 0.0);
    }


    /// The drawing says what the bindings do: each control it names is
    /// bound, in `crate::BINDINGS`, to the action its label stands for.
    #[test]
    fn labels_follow_the_bindings() {
        use crate::{Action, Command, PadInput};
        let bound = |i: usize| {
            crate::BINDINGS.iter().filter_map(|b| match b.pad {
                Some(PadInput::Button(j)) if j == i => Some(b.action),
                Some(PadInput::Buttons { positive, negative }) if positive == i || negative == i => Some(b.action),
                Some(PadInput::Axis(a)) if (i == STICK_L && a < 2) || (i == STICK_R && (2..4).contains(&a)) => Some(b.action),
                _ => None,
            }).collect::<Vec<_>>()
        };
        let expect = |i: usize, a: Action| assert!(bound(i).contains(&a), "{i}: {:?}", bound(i));
        expect(6, Action::Yaw);
        expect(7, Action::Yaw);
        expect(4, Action::Throttle);
        expect(5, Action::Throttle);
        expect(8, Action::Do(Command::StartOnRunway));
        expect(12, Action::Trim);
        expect(14, Action::Do(Command::FlapsUp));
        expect(STICK_L, Action::Pitch);
        expect(10, Action::Do(Command::LevelTrim));
        expect(9, Action::Do(Command::TogglePause));
        expect(3, Action::Do(Command::ToggleCamera));
        expect(2, Action::Do(Command::ToggleActions));
        expect(0, Action::Brake);
        expect(STICK_R, Action::LookYaw);
        expect(11, Action::Do(Command::RecenterLook));
    }

    #[test]
    fn values_are_five_characters() {
        assert_eq!(signed(0.48), "+.48");
        assert_eq!(signed(-0.25), "−.25");
        assert_eq!(signed(0.0), " .00");
        assert_eq!(signed(1.0), "+1.00");
        assert_eq!(unsigned(0.62), ".62");
        assert_eq!(unsigned(1.0), "1.00");
    }
}
