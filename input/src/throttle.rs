//! Bumper gestures use frame time, independent of platform clocks.
use crate::{Function, Pad, gamepad::{PRESSED, held}};
use serde::{Deserialize, Serialize};

pub const STEP: f64 = 0.05;
pub const HOLD_DELAY: f64 = 0.30;
pub const DOUBLE_TAP: f64 = 0.30;
pub const RATE: f64 = 0.5;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Throttle {
    clock: f64,
    last: [Option<f64>; 2],
    held: [f64; 2],
    saturated: [bool; 2],
    pad: Option<u32>,
}

/// Whether a button is down, by its number.
pub fn down(pad: Option<&Pad>, button: usize) -> bool {
    pad.and_then(|p| p.buttons.get(button))
        .is_some_and(|v| *v > PRESSED)
}

impl Throttle {
    /// A pad takeover or reconnect starts with release required. Its wake
    /// press cannot adjust power or complete a gesture from another pad.
    pub fn advance(&mut self, value: f64, pad: Option<&Pad>, before: Option<&Pad>, dt: f64) -> f64 {
        let elapsed = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.clock += elapsed;
        let dt = elapsed.min(0.25);
        if self.pad != pad.map(|p| p.index) || before.is_none() {
            self.last = [None; 2];
            self.held = [0.0; 2];
            self.saturated = [true; 2];
            self.pad = pad.map(|p| p.index);
        }
        let mut result = value;
        // Opposite bumpers cancel rather than allowing order to decide.
        let down = |pad: Option<&Pad>, function| pad.is_some_and(|pad| held(pad, function));
        if down(pad, Function::ThrottleDown) && down(pad, Function::ThrottleUp) {
            self.last = [None; 2];
            self.saturated = [true; 2];
            return value;
        }
        for (i, button) in [Function::ThrottleDown, Function::ThrottleUp].into_iter().enumerate() {
            if !down(pad, button) {
                self.held[i] = 0.0;
                self.saturated[i] = false;
                continue;
            }
            let direction = if i == 0 { -1.0 } else { 1.0 };
            if !down(before, button) && !self.saturated[i] {
                let double = self.last[i].is_some_and(|t| self.clock - t <= DOUBLE_TAP + 1e-9);
                self.last[1 - i] = None;
                self.last[i] = if double { None } else { Some(self.clock) };
                if double {
                    result = if i == 0 { 0.0 } else { 1.0 };
                    self.saturated[i] = true;
                } else {
                    result += direction * STEP;
                }
            }
            let previous = self.held[i];
            self.held[i] += dt;
            if !self.saturated[i] {
                result += direction
                    * RATE
                    * ((self.held[i] - HOLD_DELAY).max(0.0) - (previous - HOLD_DELAY).max(0.0));
            }
        }
        result.clamp(0.0, 1.0)
    }
}

/// A helicopter's collective, by keys and buttons: it moves while one is
/// held, first slowly and then faster, and stays where it is put. No gesture
/// sends it to a stop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Collective {
    /// Which way it is held, and for how long, s.
    way: f64,
    held: f64,
}

/// How fast the collective moves at first and after `QUICKENS` seconds, of
/// its travel a second. A tap of a tenth of a second is 0.6 % of its travel:
/// in a hover, 30 ft/min.
pub const LIFT_RATES: [f64; 2] = [0.06, 0.45];
pub const QUICKENS: f64 = 1.2;

impl Collective {
    /// The collective `dt` seconds on, held `way`, -1 to 1.
    pub fn advance(self, value: f64, way: f64, dt: f64) -> (Collective, f64) {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.25) } else { 0.0 };
        if way == 0.0 {
            return (Collective::default(), value);
        }
        let held = if self.way * way > 0.0 { self.held } else { 0.0 } + dt;
        let [slow, fast] = LIFT_RATES;
        let rate = slow + (fast - slow) * (held / QUICKENS).min(1.0).powi(2);
        (Collective { way, held }, (value + way * rate * dt).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pad(button: Option<usize>) -> Pad {
        let mut p = Pad {
            buttons: vec![0.0; 17],
            ..Pad::default()
        };
        if let Some(b) = button {
            p.buttons[b] = 1.0;
        }
        p
    }
    #[test]
    fn double_tap_deadline_uses_elapsed_time_even_after_a_slow_frame() {
        let (rest, right) = (pad(None), pad(Some(5)));
        for (gap, expected) in [(0.29, 1.0), (0.31, 0.5)] {
            let mut g = Throttle::default();
            g.advance(0.4, Some(&rest), Some(&rest), 0.01);
            let value = g.advance(0.4, Some(&right), Some(&rest), 0.01);
            g.advance(value, Some(&rest), Some(&right), gap);
            assert!((g.advance(value, Some(&right), Some(&rest), 0.01) - expected).abs() < 1e-9);
        }
    }
    #[test]
    fn step_hold_double_tap_and_pad_boundaries() {
        let (rest, right, left) = (pad(None), pad(Some(5)), pad(Some(4)));
        let mut gesture = Throttle::default();
        gesture.advance(0.4, Some(&rest), Some(&rest), 0.01);
        let value = gesture.advance(0.4, Some(&right), Some(&rest), 0.01);
        assert!((value - 0.45).abs() < 1e-9);
        gesture.advance(value, Some(&rest), Some(&right), 0.1);
        assert_eq!(gesture.advance(value, Some(&right), Some(&rest), 0.1), 1.0);
        // Opposite button breaks the double tap chain.
        gesture.advance(0.6, Some(&rest), Some(&right), 0.01);
        assert!((gesture.advance(0.6, Some(&left), Some(&rest), 0.01) - 0.55).abs() < 1e-9);
        gesture.advance(0.6, Some(&rest), Some(&left), 0.01);
        assert!((gesture.advance(0.6, Some(&right), Some(&rest), 0.01) - 0.65).abs() < 1e-9);
        // First-seen held bumper is inert, even during a long hold.
        let mut gesture = Throttle::default();
        assert_eq!(gesture.advance(0.4, Some(&right), None, 0.1), 0.4);
        assert_eq!(gesture.advance(0.4, Some(&right), Some(&right), 0.25), 0.4);
        gesture.advance(0.4, Some(&rest), Some(&right), 0.1);
        let mut value = gesture.advance(0.4, Some(&right), Some(&rest), 0.01);
        for _ in 0..100 {
            value = gesture.advance(value, Some(&right), Some(&right), 0.01);
        }
        assert!((value - 0.805).abs() < 1e-8, "{value}");
    }
}
