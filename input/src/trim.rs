//! How a trim moves while its key, d-pad button or Aircraft Actions
//! arrow is held: one fine step when it goes down, then, held, slowly
//! and faster the longer it is held, up to a fast rate.
//!
//! Where it has got to is a function of how long it has been held and
//! nothing else, `travel`: a frame moves it by the travel at the end of
//! the frame less the travel at its start. So a hold of the same length
//! moves it as far at any frame rate, and a press moves it one `STEP`
//! in the frame that sees it, however short: even one in which no time
//! passes, as on a page that is held between steps (`stepped`).
//!
//! The law, for a hold of t seconds:
//!
//! ```text
//! travel(t) = 0                                       not held
//!           = STEP                                    0 <= t <= DELAY
//!           = STEP + SLOW * TIME * (e^((t - DELAY) / TIME) - 1)
//!                                                     until the rate is FAST
//!           = ... + FAST * (t - DELAY - t_fast)       after
//! ```
//!
//! The rate grows e-fold every `TIME` from `SLOW` to `FAST`. Held a
//! second, the trim moves 0.9% of its travel; two seconds, 7%; from
//! one end to the other (2 of travel) takes 4.4 s.
//!
//! `STEP` is what a pilot needs, `flightlab::trim_sensitivity` (README,
//! The flight model, Trim): at cruise the steady vertical speed moves
//! about 200 fpm per 1% of travel in the 172S at 115 KTAS and 300 fpm in
//! the PC-21 at 300 KTAS. A step of 0.1% is 20 and 30 fpm, within the
//! 50 fpm a pilot holds level by; each aircraft's `controls_test.rs`
//! holds it to that.

/// The trim's travel either way is 1 (`sim::Controls::trim`); one step
/// is a thousandth of that, 0.1%.
pub const STEP: f64 = 0.001;
/// How long a held input moves only its first step, s: as long as a tap
/// lasts, and the throttle bumpers' wait before they ramp.
pub const DELAY: f64 = 0.3;
/// The rate held past `DELAY`, of the travel a second; how long it takes
/// to grow e-fold, s; the most it grows to.
pub const SLOW: f64 = 0.005;
pub const TIME: f64 = 0.5;
pub const FAST: f64 = 1.0;

/// How far a trim has moved after being held `seconds`: a step as soon
/// as it is pressed.
pub fn travel(seconds: f64) -> f64 {
    if seconds < 0.0 {
        return 0.0;
    }
    let ramp = (seconds - DELAY).max(0.0);
    // When the rate reaches FAST.
    let fast = TIME * (FAST / SLOW).ln();
    let growing = ramp.min(fast);
    STEP + SLOW * TIME * ((growing / TIME).exp() - 1.0) + FAST * (ramp - growing)
}

/// One trim's input: which way it is held and for how long, s.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Held {
    pub direction: i8,
    pub seconds: f64,
}

/// The hold after a frame of `dt` seconds with the input at `input`
/// (-1 to 1; held either way past half), and how far the frame moves the
/// trim. Turned the other way it starts afresh, with a step.
pub fn advance(held: Held, input: f64, dt: f64) -> (Held, f64) {
    let direction = if input > 0.5 { 1 } else if input < -0.5 { -1 } else { 0 };
    if direction == 0 {
        return (Held::default(), 0.0);
    }
    // Pressed in this frame, it had not moved at all before.
    let (from, before) = if held.direction == direction { (held.seconds, travel(held.seconds)) } else { (0.0, 0.0) };
    let to = from + dt;
    (Held { direction, seconds: to }, direction as f64 * (travel(to) - before))
}

/// The three trims' holds: elevator, aileron, rudder.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Holds {
    pub pitch: Held,
    pub roll: Held,
    pub yaw: Held,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a trim is after holding it `seconds` at `hz` frames a
    /// second, from the centre.
    fn held(seconds: f64, hz: f64) -> f64 {
        let frames = (seconds * hz).round() as usize;
        let (_, at) = (0..frames).fold((Held::default(), 0.0), |(h, at), _| {
            let (h, d) = advance(h, 1.0, 1.0 / hz);
            (h, at + d)
        });
        at
    }

    #[test]
    fn a_tap_is_one_step_at_any_frame_rate() {
        for hz in [30.0, 60.0, 120.0, 240.0] {
            assert!((held(1.0 / hz, hz) - STEP).abs() < 1e-12, "{hz} Hz");
            // Held as long as a tap lasts, still one step.
            assert!((held(0.25, hz) - STEP).abs() < 1e-12, "{hz} Hz");
        }
        // A press in a frame in which no time passes, still one step.
        assert_eq!(advance(Held::default(), 1.0, 0.0).1, STEP);
    }

    #[test]
    fn held_it_speeds_up_and_goes_as_far_at_any_frame_rate() {
        for seconds in [0.5, 1.0, 2.0, 3.0, 4.0] {
            let at: Vec<f64> = [30.0, 60.0, 120.0].iter().map(|&hz| held(seconds, hz)).collect();
            assert!(at.iter().all(|x| (x - at[0]).abs() < 1e-9), "{seconds} s: {at:?}");
            assert!((at[0] - travel(seconds)).abs() < 1e-9);
        }
        // Each half second held moves it further than the one before,
        // until it moves at the fast rate.
        let moved: Vec<f64> = (0..8).map(|k| travel(0.5 * (k + 1) as f64) - travel(0.5 * k as f64)).collect();
        assert!(moved.windows(2).skip(1).all(|w| w[1] > w[0] || w[1] == 0.5 * FAST), "{moved:?}");
        // A second held is under 1%; the whole travel, end to end, in
        // under five seconds.
        assert!(travel(1.0) < 0.01, "{}", travel(1.0));
        assert!(travel(4.5) > 2.0, "{}", travel(4.5));
    }

    #[test]
    fn turned_the_other_way_or_let_go_it_starts_afresh() {
        let (h, _) = (0..120).fold((Held::default(), 0.0), |(h, _), _| advance(h, 1.0, 1.0 / 60.0));
        let (back, moved) = advance(h, -1.0, 1.0 / 60.0);
        assert_eq!((back.direction, moved), (-1, -STEP));
        let (off, moved) = advance(h, 0.0, 1.0 / 60.0);
        assert_eq!((off, moved), (Held::default(), 0.0));
    }
}
