//! A stick worked as a d-pad: how the right stick moves through the
//! Aircraft Actions list (`session::actions`) while the left flies.
//!
//! One direction at a time. Pushed past `ON` of its travel, the stick
//! holds the direction of the axis it is pushed furthest along (a
//! diagonal is one or the other, never both); it keeps that direction,
//! whatever the other axis does, until its deflection along it falls
//! below `OFF`, and then holds nothing until it is pushed past `ON`
//! again: back to the centre re-arms it, and a stick resting between the
//! two does nothing.
//!
//! Held, it makes a step as it is pushed, another `DELAY` later, and then
//! steps at `RATE` a second, a rate growing e-fold every `TIME` up to
//! `FASTEST`. How many steps a hold has made is a function of how long
//! it has been held and nothing else, `count`: a frame makes the count at
//! its end less the count at its start, so a hold makes as many steps at
//! any frame rate, and a push makes its step in the frame that sees it.
//! A trim's row is moved instead by the trims' own law (`trim::advance`)
//! with the direction held, as the d-pad moves it.
//!
//! The thresholds are of the axes as the pad reports them, before the
//! stick's deadzone, its curve and its snap to an axis
//! (`gamepad::stick`, `gamepad::ANGULAR_DEADZONE`): taking one axis at a
//! time is this rule's own.

/// Past this, of the stick's travel, it holds a direction; below `OFF`
/// along that direction it lets go.
pub const ON: f64 = 0.5;
pub const OFF: f64 = 0.3;
/// How long a hold makes only its first step, s.
pub const DELAY: f64 = 0.4;
/// The steps a second after `DELAY`; how long the rate takes to grow
/// e-fold, s; the most it grows to.
pub const RATE: f64 = 6.0;
pub const TIME: f64 = 1.0;
pub const FASTEST: f64 = 20.0;

/// How many steps a hold of `seconds` has made: one as it starts, a
/// second at `DELAY`, then one for each whole step of the growing rate.
pub fn count(seconds: f64) -> i32 {
    if seconds < 0.0 {
        return 0;
    }
    if seconds < DELAY {
        return 1;
    }
    let after = seconds - DELAY;
    let growing = after.min(TIME * (FASTEST / RATE).ln());
    let repeats = RATE * TIME * ((growing / TIME).exp() - 1.0) + FASTEST * (after - growing);
    // A hair over a whole step counts it, whatever the rounding of the
    // frames' times that add up to it.
    2 + (repeats + 1e-9).floor() as i32
}

/// The direction a stick holds, a unit step across (x, right) or along
/// (y, down, as the pad reports it), and for how long, s.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Held {
    pub direction: (i8, i8),
    pub seconds: f64,
}

/// The hold after a frame of `dt` seconds with the stick at `(x, y)`,
/// and the steps the frame makes, across and along: only one of the two
/// is not 0.
pub fn advance(held: Held, (x, y): (f64, f64), dt: f64) -> (Held, (i32, i32)) {
    let (x, y) = (finite(x), finite(y));
    let dt = finite(dt).max(0.0);
    let along = |(dx, dy): (i8, i8)| x * dx as f64 + y * dy as f64;
    // Kept, it goes on from where it was; pushed afresh, it had made no
    // step before this frame.
    let (direction, from, before) = if held.direction != (0, 0) && along(held.direction) >= OFF {
        (held.direction, held.seconds, count(held.seconds))
    } else if x.abs().max(y.abs()) > ON {
        let sign = |v: f64| if v > 0.0 { 1 } else { -1 };
        (if x.abs() >= y.abs() { (sign(x), 0) } else { (0, sign(y)) }, 0.0, 0)
    } else {
        return (Held::default(), (0, 0));
    };
    let to = from + dt;
    let n = count(to) - before;
    (Held { direction, seconds: to }, (direction.0 as i32 * n, direction.1 as i32 * n))
}

fn finite(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The steps a stick held at `at` for `seconds` makes at `hz`.
    fn hold(at: (f64, f64), seconds: f64, hz: f64) -> (i32, i32) {
        let frames = (seconds * hz).round() as usize;
        let (_, steps) = (0..frames).fold((Held::default(), (0, 0)), |(h, s), _| {
            let (h, d) = advance(h, at, 1.0 / hz);
            (h, (s.0 + d.0, s.1 + d.1))
        });
        steps
    }

    #[test]
    fn a_push_is_one_step_at_any_frame_rate() {
        for hz in [30.0, 60.0, 120.0, 240.0] {
            assert_eq!(hold((0.0, -1.0), 1.0 / hz, hz), (0, -1), "{hz} Hz up");
            assert_eq!(hold((0.8, 0.0), 0.3, hz), (1, 0), "{hz} Hz right, held under the delay");
        }
        // Pushed in a frame in which no time passes, still one step.
        assert_eq!(advance(Held::default(), (0.0, 1.0), 0.0).1, (0, 1));
    }

    #[test]
    fn held_it_repeats_faster_and_as_often_at_any_frame_rate() {
        for seconds in [0.5, 1.0, 1.5, 2.0, 3.0] {
            let steps: Vec<i32> = [30.0, 60.0, 120.0].iter().map(|&hz| hold((0.0, 1.0), seconds, hz).1).collect();
            assert!(steps.iter().all(|&s| s == steps[0]), "{seconds} s: {steps:?}");
            assert_eq!(steps[0], count(seconds), "{seconds} s");
        }
        // The second step at the delay; each half second after makes more
        // steps than the one before, up to the fastest rate.
        assert_eq!((count(DELAY - 1e-6), count(DELAY)), (1, 2));
        let made: Vec<i32> = (0..8).map(|k| count(DELAY + 0.5 * (k + 1) as f64) - count(DELAY + 0.5 * k as f64)).collect();
        assert!(made.windows(2).all(|w| w[1] >= w[0]), "{made:?}");
        assert!(made[0] >= 3 && made[7] >= (0.5 * FASTEST) as i32 - 1, "{made:?}");
    }

    #[test]
    fn the_dominant_axis_wins_and_keeps_its_direction() {
        // A diagonal moves one way only.
        assert_eq!(hold((0.7, 0.6), 0.1, 60.0), (1, 0));
        assert_eq!(hold((-0.55, -0.7), 0.1, 60.0), (0, -1));
        // Held right, swung round towards down: still right, until the
        // deflection to the right falls below OFF; then down needs a
        // push past ON, which it has.
        let (h, _) = advance(Held::default(), (0.9, 0.0), 1.0 / 60.0);
        let (h, s) = advance(h, (0.4, 0.9), 1.0 / 60.0);
        assert_eq!((h.direction, s), ((1, 0), (0, 0)));
        let (h, s) = advance(h, (0.2, 0.9), 1.0 / 60.0);
        assert_eq!((h.direction, s), ((0, 1), (0, 1)));
    }

    #[test]
    fn it_lets_go_below_off_and_rearms_only_past_on() {
        let (h, _) = advance(Held::default(), (0.0, -0.9), 1.0 / 60.0);
        // Eased back, but past OFF: held, no new step.
        let (h, s) = advance(h, (0.0, -0.35), 1.0 / 60.0);
        assert_eq!((h.direction, s), ((0, -1), (0, 0)));
        // Below OFF: let go; between OFF and ON, nothing.
        let (h, s) = advance(h, (0.0, -0.25), 1.0 / 60.0);
        assert_eq!((h, s), (Held::default(), (0, 0)));
        let (h, s) = advance(h, (0.0, -0.45), 1.0 / 60.0);
        assert_eq!((h, s), (Held::default(), (0, 0)));
        // Past ON again: a step.
        let (h, s) = advance(h, (0.0, -0.6), 1.0 / 60.0);
        assert_eq!((h.direction, s), ((0, -1), (0, -1)));
        // Flicked through the centre between two frames: the other way,
        // a step.
        let (h, s) = advance(h, (0.0, 0.9), 1.0 / 30.0);
        assert_eq!((h.direction, s), ((0, 1), (0, 1)));
        // Nothing that is not a number holds anything.
        assert_eq!(advance(h, (f64::NAN, 0.0), f64::NAN), (Held::default(), (0, 0)));
    }
}
