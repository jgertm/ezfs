//! A throttle lever that has a position of its own, beside keys, buttons
//! and starts that also set the throttle.
//!
//! The lever takes the throttle when it is moved, and not before: a
//! flight that starts with the engine at idle stays there with the lever
//! wherever it was left. The throttle then runs to the lever at `RATE`,
//! so that nothing jumps, and from there on is the lever, position for
//! position. Anything else that sets the throttle takes it back until the
//! lever is moved again. Of several levers, the one moved last is given
//! (`gamepad::poll`); a new one takes the throttle in the same way.

use serde::{Deserialize, Serialize};

/// How far the lever has to move to take the throttle, of its travel:
/// more than its sensor wanders at rest.
pub const TAKES: f64 = 0.02;

/// How fast the throttle runs to a lever that has just taken it, of its
/// travel a second.
pub const RATE: f64 = 2.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lever {
    /// The device the lever is on.
    of: u32,
    /// Where the lever was when the throttle was last something else's.
    rest: Option<f64>,
    /// The throttle as the lever last set it, while the lever has it.
    set: Option<f64>,
    /// The throttle has reached the lever.
    met: bool,
}

impl Lever {
    /// The device it is on.
    pub fn of(&self) -> u32 {
        self.of
    }

    /// The same, in a program that takes the flight over and knows the device
    /// as `of`: where the lever was moved meanwhile, the throttle runs to it.
    pub fn handed(self, of: u32) -> Lever {
        Lever { of, met: false, ..self }
    }
}

/// The throttle `dt` seconds on: `throttle` is where everything else
/// leaves it, `lever` where the lever is, if it is there and says so.
pub fn advance(state: Lever, throttle: f64, lever: Option<(u32, f64)>, dt: f64) -> (Lever, f64) {
    let Some((of, at)) = lever else {
        // Gone, or silent since it came: the throttle stays, and the
        // lever has it still if it comes back where it was.
        return (state, throttle);
    };
    let state = if state.of == of { state } else { Lever { of, ..Lever::default() } };
    let had = state.set.is_some_and(|set| set == throttle);
    if !had {
        let rest = if state.set.is_some() { at } else { state.rest.unwrap_or(at) };
        if (at - rest).abs() <= TAKES {
            return (Lever { of, rest: Some(rest), set: None, met: false }, throttle);
        }
    }
    let met = had && state.met;
    let step = RATE * if dt.is_finite() { dt.clamp(0.0, 0.25) } else { 0.0 };
    let next = if met { at } else { throttle + (at - throttle).clamp(-step, step) };
    (Lever { of, rest: Some(at), set: Some(next), met: met || next == at }, next)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f64 = 1.0 / 60.0;

    fn run(state: Lever, throttle: f64, lever: Option<f64>, frames: usize) -> (Lever, f64) {
        (0..frames).fold((state, throttle), |(s, t), _| advance(s, t, lever.map(|at| (0, at)), FRAME))
    }

    #[test]
    fn a_lever_left_alone_moves_nothing() {
        // Half open, on an aircraft parked at idle; its sensor wanders.
        let (state, t) = run(Lever::default(), 0.0, Some(0.5), 60);
        assert_eq!(run(state, t, Some(0.51), 60).1, 0.0);
    }

    #[test]
    fn moved_it_takes_the_throttle_without_a_jump_and_then_is_it() {
        let (state, _) = run(Lever::default(), 0.0, Some(0.5), 1);
        let (state, t) = run(state, 0.0, Some(0.55), 1);
        assert!(t > 0.0 && t <= RATE * FRAME + 1e-12, "{t}");
        let (state, t) = run(state, t, Some(0.55), 30);
        assert_eq!(t, 0.55);
        // Met: a slam is there in the same frame, and small moves count.
        let (state, t) = advance(state, t, Some((0, 1.0)), FRAME);
        assert_eq!(t, 1.0);
        assert_eq!(advance(state, t, Some((0, 0.999)), FRAME).1, 0.999);
    }

    #[test]
    fn whatever_else_sets_the_throttle_takes_it_back() {
        let (state, _) = run(Lever::default(), 0.0, Some(0.0), 1);
        let (state, t) = run(state, 0.0, Some(0.6), 60);
        assert_eq!(t, 0.6);
        // A key opened it, or a flight started afresh at idle.
        for other in [0.61, 0.0] {
            let (state, t) = run(state, other, Some(0.6), 60);
            assert_eq!(t, other);
            // Until the lever is moved.
            assert_eq!(run(state, t, Some(0.7), 60).1, 0.7);
        }
    }

    #[test]
    fn unplugged_it_leaves_the_throttle_and_back_it_has_it_still() {
        let (state, _) = run(Lever::default(), 0.0, Some(0.0), 1);
        let (state, t) = run(state, 0.0, Some(0.6), 60);
        let (state, t) = run(state, t, None, 60);
        assert_eq!(t, 0.6);
        assert_eq!(advance(state, t, Some((0, 0.6)), FRAME).1, 0.6);
    }
}
