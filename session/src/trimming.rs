//! Whether the pilot holds a steady force that the trim can take away, for
//! the tutorial's coach (`crate::arrival`).
//!
//! The pilot sets the nose with the elevator first, holds it there, and then
//! trims the force away, so that the aircraft holds the attitude without the
//! pilot (FAA-H-8083-3C, p. 3-10). So trim is asked for only after the speed
//! has settled, and only against a force that is really held. It is asked for
//! once: one who does not trim hears it again only after another change of speed,
//! power or flaps. One who does hears it again when another force stays.
//!
//! A key, a mouse and a sprung stick give no force to feel, but the force of
//! the control in the simulation is the same (`sim::Controls::pitch`): what
//! counts is its mean, so taps of a key count as a hold does.

use serde::{Deserialize, Serialize};

use crate::arrival::Advice;
use crate::pilot::Seen;

const KNOT: f64 = 1852.0 / 3600.0;

/// The force that a whole travel of the 172S's trim takes away at 95 kt, of
/// the control's most; it goes with the air's pressure. Flown in this
/// simulation: 1.26 at 95 kt, 0.7 to 0.9 at 65 to 75.
const PULLS: f64 = 1.26;
const AT: f64 = 95.0 * KNOT;

/// The mean of the force is taken over this, s, and that of the speed's rate.
const MEAN: f64 = 1.5;
const SMOOTHS: f64 = 0.7;
/// The same of the trim's own rate.
const RUNS: f64 = 0.1;
/// Slower than this, 1/s, the trim is at rest.
const STILL: f64 = 0.005;

/// A mean force larger than this is worth a trim, and one smaller than that is
/// trimmed: 3 and 1.5 % of the trim's travel at 95 kt.
pub const HEAVY: f64 = 0.04;
pub const LIGHT: f64 = 0.02;

/// The speed has settled when it changes by less than this, m/s². It lets the
/// 172S slow down level with the throttle closed: there the trim follows.
const SETTLED: f64 = 1.8 * KNOT;
/// How long a pilot takes to release the trim after the words go away, s: the
/// words go away so much before the aircraft is in trim.
const REACTS: f64 = 0.3;
/// The bank up to which a pull is not the turn's, rad.
const BANK: f64 = 0.32;
/// How long the force is held before it is spoken of, s.
const STEADY: f64 = 3.0;
/// How long the words stay for one who does not trim, s.
const LONG: f64 = 10.0;
/// How long the words to release the trim stay at least, s. They come only for
/// one who holds it so long after the words that asked for it.
const RELEASES: f64 = 1.0;
const LATE: f64 = 0.6;
/// What is another flight condition: so much more or less speed, m/s, or
/// throttle.
const CHANGES: (f64, f64) = (8.0 * KNOT, 0.15);

/// A flight condition that trim was asked for in, and the way of the force.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Asked {
    ias: f64,
    throttle: f64,
    flaps: f64,
    way: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Trimming {
    /// The mean force that is held, + a pull: what is left for the trim.
    pub off: f64,
    /// The trim and the airspeed, m/s, a frame before, and the airspeed's rate.
    was: Option<(f64, f64)>,
    rate: f64,
    /// How fast the trim takes the force away now, 1/s.
    #[serde(default)]
    runs: f64,
    /// The force that the trim has taken away since the step began, + a pull.
    #[serde(default)]
    pub taken: f64,
    /// How long a force has been held steadily, s.
    steady: f64,
    /// Whether trim is asked for now, for how long without an answer, s, and
    /// where it was asked for last.
    asks: bool,
    told: f64,
    asked: Option<Asked>,
    /// Which way the trim still runs after it is right, + nose up, and since
    /// when, s.
    #[serde(default)]
    past: Option<(f64, f64)>,
}

impl Trimming {
    /// A frame of `dt` s later. `may`: whether the step asks for trim now;
    /// `heard`: whether the words show.
    pub fn after(self, seen: &Seen, may: bool, heard: bool, dt: f64) -> Trimming {
        let (c, t) = (&seen.controls, &seen.telemetry);
        let (trim, ias) = self.was.unwrap_or((c.trim, t.ias));
        let moved = c.trim - trim;
        // What the trim takes away is gone at once, before the hand yields.
        let took = PULLS * (t.ias / AT).powi(2) * moved;
        let runs = if dt > 0.0 { self.runs + (took / dt - self.runs) * (dt / RUNS).min(1.0) } else { self.runs };
        let off = self.off - took;
        let off = off + (c.pitch - off) * (dt / MEAN).min(1.0);
        let rate = if dt > 0.0 { self.rate + ((t.ias - ias) / dt - self.rate) * (dt / SMOOTHS).min(1.0) } else { self.rate };
        let held = may && off.abs() > HEAVY && off * self.off > 0.0 && rate.abs() < SETTLED && t.roll.abs() < BANK;
        let steady = if held { self.steady + dt } else { 0.0 };
        let way = off.signum();
        let anew = self.asked.is_none_or(|a| (t.ias - a.ias).abs() > CHANGES.0 || (c.throttle - a.throttle).abs() > CHANGES.1 || c.flaps != a.flaps || way != a.way);
        // What is left when the pilot has released the trim.
        let left = (off - runs * REACTS) * self.asked.map_or(way, |a| a.way);
        let told = if !self.asks || moved * way > 0.0 { 0.0 } else { self.told + if heard { dt } else { 0.0 } };
        let asks = may && if self.asks { left > LIGHT && told < LONG } else { anew && steady >= STEADY };
        // The hand yields a moment after the trim: what it still holds is not new.
        let steady = if self.asks && left <= LIGHT { 0.0 } else { steady };
        let asked = match () {
            _ if asks => Some(Asked { ias: t.ias, throttle: c.throttle, flaps: c.flaps, way }),
            // Trimmed away: a force that comes later is another one.
            _ if self.asks && left <= LIGHT => None,
            _ => self.asked,
        };
        let past = match self.past {
            _ if !may || asks => None,
            None => (self.asks && left <= LIGHT).then_some((self.asked.map_or(way, |a| a.way), 0.0)),
            // Released in time, nothing is said.
            Some((way, since)) => (moved * way > 0.0 || (LATE..LATE + RELEASES).contains(&since)).then_some((way, since + dt)),
        };
        Trimming { off, was: Some((c.trim, t.ias)), rate, runs, taken: self.taken + took, steady, asks, told, asked, past }
    }

    /// The same with other words to read first.
    pub fn later(self) -> Trimming {
        Trimming { steady: 0.0, ..self }
    }

    /// What it asks for: the trim to the side that the force is held to, and
    /// then its release.
    pub fn advice(&self) -> Option<Advice> {
        let past = self.past.filter(|(_, since)| *since >= LATE).map(|(way, _)| if way > 0.0 { Advice::ReleaseUp } else { Advice::ReleaseDown });
        if self.asks { Some(if self.off > 0.0 { Advice::TrimUp } else { Advice::TrimDown }) } else { past }
    }

    /// Whether the trim runs now.
    pub fn runs(&self) -> bool {
        self.runs.abs() > STILL
    }

    /// Whether a push has been trimmed away, or will be when the pilot has
    /// released the trim.
    pub fn takes_the_push(&self) -> bool {
        self.off - self.runs * REACTS > -LIGHT
    }

    /// Whether the aircraft is in trim at a speed that has settled, the trim
    /// released.
    pub fn light(&self) -> bool {
        self.off.abs() < HEAVY && self.rate.abs() < SETTLED && self.runs.abs() < STILL && !self.asks
    }
}
