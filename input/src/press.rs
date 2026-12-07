//! A button pressed briefly or held: the Aircraft Actions button opens
//! the list on a short press and toggles the autopilot on a long one
//! (`session::actions`).
//!
//! A short press is known only when the button comes up before `LONG`:
//! so it acts on release, and a long press never opens the list on its
//! way to `LONG`. A long press acts the moment it reaches `LONG`, while
//! the button is still held, so that the pilot feels when it took, and
//! its release then does nothing. How long it has been held is a sum of
//! the frames' times, so it is the same at any frame rate.

/// How long a press must be held to be a long one, s: UIKit's
/// `UILongPressGestureRecognizer.minimumPressDuration` default, 0.5 s,
/// and Android's `ViewConfiguration` long-press timeout (500 ms until
/// Android 12, 400 ms since): what a phone's users, who long-press
/// every day, are used to, and twice the 0.2 s a quick tap of a pad's
/// button lasts at most.
pub const LONG: f64 = 0.5;

/// A button's press as it goes on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Press {
    /// The button is down, in a press that began with it seen up.
    pub down: bool,
    /// How long it has been down, s.
    pub held: f64,
    /// It has been held to `LONG` already: its release does nothing.
    pub long: bool,
}

/// What a press came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    Short,
    Long,
}

/// The press `dt` seconds on, with the button `down` now and `was` a
/// frame ago (None: the pad was not seen a frame ago, and a button found
/// down is not a press: `gamepad::poll`), and what it came to, if
/// anything, this frame.
pub fn advance(press: Press, down: bool, was: Option<bool>, dt: f64) -> (Press, Option<Gesture>) {
    if !down {
        let short = press.down && !press.long;
        return (Press::default(), short.then_some(Gesture::Short));
    }
    if !press.down {
        // Only a press that began with the button seen up counts.
        // It has been down for up to this frame's time.
        let begun = was == Some(false);
        return (Press { down: begun, held: if begun { dt } else { 0.0 }, ..Press::default() }, None);
    }
    let held = press.held + dt;
    let long = !press.long && held >= LONG - 1e-9;
    (Press { down: true, held, long: press.long || long }, long.then_some(Gesture::Long))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Holds the button for `frames` frames of `dt` and lets it go:
    /// what happened, frame by frame.
    fn hold(frames: usize, dt: f64) -> Vec<Option<Gesture>> {
        let mut press = Press::default();
        let mut was = false;
        let mut out = Vec::new();
        for i in 0..=frames {
            let down = i < frames;
            let (next, gesture) = advance(press, down, Some(was), dt);
            press = next;
            was = down;
            out.push(gesture);
        }
        out
    }

    #[test]
    fn a_tap_acts_on_release_and_a_hold_at_the_long_time_once() {
        let fired = |g: Vec<Option<Gesture>>| g.into_iter().enumerate().filter_map(|(i, g)| g.map(|g| (i, g))).collect::<Vec<_>>();
        // A tap of six frames at 60 Hz: one short press, as it comes up.
        assert_eq!(fired(hold(6, 1.0 / 60.0)), vec![(6, Gesture::Short)]);
        // Held a second: long once, as it reaches half a second, and
        // nothing on release.
        assert_eq!(fired(hold(60, 1.0 / 60.0)), vec![(29, Gesture::Long)]);
        // The same at 30 Hz and at 144.
        assert_eq!(fired(hold(30, 1.0 / 30.0)), vec![(14, Gesture::Long)]);
        assert_eq!(fired(hold(144, 1.0 / 144.0)), vec![(71, Gesture::Long)]);
        // Just short of the long time is still short.
        assert_eq!(fired(hold(29, 1.0 / 60.0)), vec![(29, Gesture::Short)]);
    }

    #[test]
    fn a_button_found_down_is_no_press() {
        // Down in the pad's first frame, or held from before: nothing,
        // however long, until it is let go and pressed again.
        let (press, g) = advance(Press::default(), true, None, 0.1);
        assert_eq!(g, None);
        let (press, g) = (0..20).fold((press, None), |(p, g), _| {
            let (p, h) = advance(p, true, Some(true), 0.1);
            (p, g.or(h))
        });
        assert_eq!(g, None);
        assert_eq!(advance(press, false, Some(true), 0.1).1, None);
        let (press, g) = advance(Press::default(), true, Some(true), 0.1);
        assert_eq!((press.down, g), (false, None));
    }
}
