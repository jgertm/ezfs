//! What a coach's advice is made of, for the fighter lessons and for the
//! tutorial's approach (`crate::arrival`): a value against the range where it
//! is to be, and words that stay long enough to be read.

use serde::{Deserialize, Serialize};

/// A value and the range where it is to be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Range {
    pub now: f64,
    pub low: f64,
    pub high: f64,
}

impl Range {
    pub fn about(now: f64, middle: f64, under: f64, over: f64) -> Range {
        Range { now, low: middle - under, high: middle + over }
    }

    /// How far it is over the range, or under it (less than 0).
    pub fn off(&self) -> f64 {
        (self.now - self.high).max(0.0) + (self.now - self.low).min(0.0)
    }

    /// Its place on a scale with the range from -1 to 1.
    pub fn place(&self) -> f64 {
        (2.0 * self.now - self.low - self.high) / (self.high - self.low).max(1e-9)
    }
}

/// How long other words are meant before they are said, s, and how long
/// words stay at least.
const MEANT: f64 = 0.5;
const STAYS: f64 = 2.5;

/// How much more another thing must matter to be said in place of what is
/// said while that is still so.
pub const MORE: f64 = 1.4;

/// What the coach says, how long it has said it, and how long it has meant
/// something else, s.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Said<A> {
    pub advice: Option<A>,
    pub stood: f64,
    pub meant: f64,
}

impl<A> Default for Said<A> {
    fn default() -> Said<A> {
        Said { advice: None, stood: 0.0, meant: 0.0 }
    }
}

impl<A: Copy + PartialEq> Said<A> {
    /// `dt` s later, with `meant` what suits now, and whether that is new.
    /// `at_once`: what is said gives way without a wait.
    pub fn after(self, meant: Option<A>, at_once: bool, dt: f64) -> (Said<A>, bool) {
        let waits = self.stood < STAYS || self.meant < MEANT;
        match self.advice {
            Some(a) if Some(a) == meant || waits && !at_once => (Said { stood: self.stood + dt, meant: if Some(a) == meant { 0.0 } else { self.meant + dt }, ..self }, false),
            None if meant.is_none() || self.meant < MEANT => (Said { meant: if meant.is_none() { 0.0 } else { self.meant + dt }, ..self }, false),
            _ => (Said { advice: meant, stood: 0.0, meant: 0.0 }, true),
        }
    }
}
