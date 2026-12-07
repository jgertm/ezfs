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
}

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
        held: (0..17).map(|i| raw.buttons.get(i).is_some_and(|&b| b > gamepad::PRESSED)).collect(),
        tuning: pad.tuning,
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
}
