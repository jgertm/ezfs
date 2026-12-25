//! The cue to raise the flaps: after a take-off or a go-around the aircraft
//! soon passes the limit speed of its flaps, and they bend and then break
//! (`sim::structure`). The cue comes some seconds before.
//!
//! It shows only while the thrust is greater than the drag, as it is when the
//! aircraft climbs or accelerates away from the ground. On an approach it is
//! less, although the speed may be nearer to the limit: the 737's is at 0.88
//! of the limit of flaps 40. An updraught lifts an aircraft on an approach
//! too, but it adds no thrust.
//!
//! The FMS and the autothrottle keep below the limit themselves, and there is
//! no cue while one of them has the throttle.

use glam::DVec3;
use serde::{Deserialize, Serialize};
use sim::atmosphere::G0;
use sim::geodesy::local;
use sim::{Aircraft, State, Telemetry};

/// The cue comes at this share of the limit speed, and goes below the other.
const NEAR: f64 = 0.85;
const AWAY: f64 = 0.75;

/// Or this long before the limit at the acceleration of the moment, s.
const LEAD: f64 = 7.0;

/// The thrust over the drag, of the weight, from which the cue may come, and
/// below which it goes: the slope of a steady climb in still air. An approach
/// has -0.05 and level flight 0.
const GAINS: f64 = 0.025;
const LOSES: f64 = -0.01;

/// The slope of the way flown, at the moment and in the mean, from which it
/// may come, and the mean below which it goes: the pilot of an approach adds
/// power too, and gains speed on the way down.
const LEVEL: f64 = -0.01;
const DOWN: f64 = -0.025;

/// The times over which the acceleration to the limit, and that thrust and
/// slope, are averaged, s: the pilot of an approach adds power for some seconds.
const SOON: f64 = 1.5;
const AWHILE: f64 = 6.0;

/// The cue, and the means that it goes by. Plain data: a part of the flight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cue {
    /// Whether it shows.
    pub on: bool,
    /// The mean acceleration along the path, m/s^2, and the mean
    /// thrust over the drag and slope.
    faster: f64,
    excess: f64,
    slope: f64,
}

impl Cue {
    /// The cue `dt` seconds on, the aircraft now in `state` with `t` read off
    /// it and the flap lever at `lever`; `by_hand`: the pilot has the throttle.
    pub fn after(self, ac: &Aircraft, before: &State, (state, t): (&State, &Telemetry), (lever, by_hand): (f64, bool), dt: f64) -> Cue {
        if !by_hand {
            return Cue::default();
        }
        if dt <= 0.0 {
            return self;
        }
        let mean = |mean: f64, now: f64, over: f64| mean + (1.0 - (-dt / over).exp()) * (now - mean);
        let speed = state.vel.length();
        let faster = mean(self.faster, (speed - before.vel.length()) / dt, SOON);
        // What the air and the engine do to the aircraft along its way
        // through the air.
        let force = (state.vel - before.vel) / dt - local(state.pos).frame * DVec3::Z * G0;
        let ahead = state.att * DVec3::new(t.alpha.cos() * t.beta.cos(), t.beta.sin(), t.alpha.sin() * t.beta.cos());
        let excess = mean(self.excess, force.dot(ahead) / G0, AWHILE);
        let climb = t.vertical_speed / speed.max(1.0);
        let slope = mean(self.slope, climb, AWHILE);
        let on = !t.on_ground && ac.structure.as_ref().and_then(|s| s.flap_limit(lever)).is_some_and(|limit| {
            let soon = t.ias + LEAD * faster.max(0.0);
            if self.on { excess > LOSES && slope > DOWN && (t.ias > AWAY * limit || soon > limit) } else { excess > GAINS && slope.min(climb) > LEVEL && (t.ias > NEAR * limit || soon > limit) }
        });
        Cue { on, faster, excess, slope }
    }
}
