//! When a frame begins. A frame reads the sticks as it begins, and then waits
//! for the surface's texture: time that it would spend in that wait is better
//! spent before it begins. So the program waits first, for a little less than
//! the last frames had to spare. A frame that begins too late misses a refresh
//! of the display, which a pilot sees: the rule leaves room for that.

/// How many frames the rule looks back on, and how many of them may have had
/// less to spare than it goes by: a file that arrives makes a frame late now
/// and then, and says nothing of the next.
const FRAMES: usize = 16;
const ODD: usize = 2;

/// What it leaves, ms: about how much a frame's work differs from that of the
/// frame before. Measured on a Steam Deck.
const ROOM: f64 = 2.0;

#[derive(Default)]
pub struct Lead {
    /// What the last frames had to spare, ms.
    spare: [f64; FRAMES],
    /// The wait asked for before the next frame, ms.
    asked: f64,
    /// When the last frame was given to the GPU, ms.
    given: f64,
}

impl Lead {
    /// How long to wait before the next frame begins, ms.
    pub fn ask(&mut self) -> f64 {
        let mut spare = self.spare;
        let (_, least, _) = spare.select_nth_unstable_by(ODD, f64::total_cmp);
        self.asked = (*least - ROOM).max(0.0);
        self.asked
    }

    /// The next frame waits for something else.
    pub fn skip(&mut self) {
        self.asked = 0.0;
    }

    /// A frame was given at `now` that waited for `waited` ms for its texture,
    /// on a display with a refresh each `tick` ms, if that is known. One that
    /// missed a refresh waited for the next: it had nothing to spare.
    pub fn given(&mut self, now: f64, waited: f64, tick: Option<f64>) {
        let met = tick.is_some_and(|tick| now - self.given < 1.5 * tick);
        self.spare.rotate_right(1);
        self.spare[0] = if met { self.asked + waited } else { 0.0 };
        (self.asked, self.given) = (0.0, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: f64 = 1000.0 / 60.0;

    /// Flies `frames` frames of `work` ms each up to their wait for a texture,
    /// which is free at each refresh, on a GPU that has no other frame: how
    /// old the sticks were at that refresh, ms, and whether the frame missed
    /// one, by frame.
    fn fly(led: bool, frames: usize, work: impl Fn(usize) -> f64) -> Vec<(f64, bool)> {
        let (mut lead, mut now) = (Lead::default(), 0.0);
        (0..frames)
            .map(|n| {
                let last = now;
                let began = last + if led { lead.ask() } else { 0.0 };
                let ready = began + work(n);
                now = ((ready / TICK).ceil()) * TICK;
                lead.given(now, now - ready, Some(TICK));
                (now - began, now - last > 1.5 * TICK)
            })
            .collect()
    }

    fn missed(flown: &[(f64, bool)]) -> usize {
        flown.iter().filter(|(_, missed)| *missed).count()
    }

    fn age(flown: &[(f64, bool)]) -> f64 {
        flown.iter().map(|(age, _)| age).sum::<f64>() / flown.len() as f64
    }

    /// Work of 7 to 9 ms, and 30 ms for a file every fiftieth frame.
    #[test]
    fn the_sticks_are_younger_and_no_more_frames_are_late() {
        let work = |n: usize| if n % 50 == 49 { 30.0 } else { 8.0 + (n as f64 * 2.4).sin() };
        let (plain, led) = (fly(false, 1000, work), fly(true, 1000, work));
        assert_eq!(missed(&led), missed(&plain));
        assert!(age(&led) < age(&plain) - 4.0, "{} and {} ms", age(&led), age(&plain));
    }

    /// Work that grows at once by more than the room: a turn towards the city.
    #[test]
    fn a_wait_that_is_too_long_ends() {
        let flown = fly(true, 200, |n| if n < 100 { 7.0 } else { 14.0 });
        assert!(missed(&flown[..100]) == 0 && missed(&flown[100..]) <= ODD + 1, "{} late", missed(&flown[100..]));
        assert_eq!(missed(&flown[110..]), 0);
    }

    #[test]
    fn a_display_of_unknown_rate_has_no_wait() {
        let mut lead = Lead::default();
        (0..100).for_each(|n| lead.given(f64::from(n) * TICK, 9.0, None));
        assert_eq!(lead.ask(), 0.0);
    }
}
