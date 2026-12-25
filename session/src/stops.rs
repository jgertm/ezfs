//! Where a pull and a push stop: at speed the full force is more than a wing
//! bears. The stop is just short of the limit loads of `sim::structure`, for
//! the aircraft's weight, its roll and its flaps as they are. A key is all or
//! nothing, and has no more than that (`stopped`). A stick, a pad's or a
//! mouse's, has the same loads spread over `SOFT` of its travel, so that half
//! of it is about half of what the wing bears (`softened`): a pilot feels
//! 40 pounds in the hand, and a player's thumb feels nothing. The rest of the
//! travel gives the full force, and only to a stick that is held there: a
//! thumb that corrects in haste meets the end of the travel, and does not mean
//! it.

use serde::{Deserialize, Serialize};
use sim::controls::THROW_TIME;
use sim::structure::strain;
use sim::{Aircraft, Controls, Earth, State, step};

/// How far short of the limit load the stop is, as a share of the limit. A
/// stick's push has as many g as a pull, for what it must leave room for is so
/// much in g: as a hand goes back, the tail lifts the way of the load before
/// the wing gives it up.
const SHORT: f64 = 0.08;

/// The share of a stick's travel that keeps within the stop: a choice.
pub const SOFT: f64 = 0.9;

/// How long a stick is held past `SOFT` before it goes beyond the stop, and
/// then until all of the force is there, s: a choice. A thumb's correction is
/// shorter, and a stick that stays there can still break a wing.
const MEANT: [f64; 2] = [1.0, 0.2];

/// How far ahead the load is looked at: until it is at its most after the
/// force has changed. That takes the hand's time, and then half of a short
/// period, which is about as many chords long in each aircraft. The steps are
/// about a chord long: longer ones damp the oscillation, and miss its
/// overshoot.
const HALF_PERIOD: f64 = 40.0;
const STEP: f64 = 1.2;

/// No wing here gives a larger coefficient of lift, flaps and all.
const MOST_LIFT: f64 = 2.5;

/// Each frame looks once with the stop of the last one, and again, at most so
/// often, while the load found is off by more than this.
const LOOKS: usize = 3;
const NEAR: f64 = 0.03;

/// In gentle flight, with less of the travel than this, a stop is good for so
/// long, s.
const GENTLE: (f64, f64) = (0.3, 0.25);

/// The hand on the pitch control, from frame to frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Hand {
    /// How long it has held a stick past `SOFT`, s, and which way.
    held: f64,
    way: f64,
    /// Where a push and a pull stop.
    stops: [Stop; 2],
}

/// The most force one way that the airframe bears.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Stop {
    force: f64,
    /// What all of the force adds to the share of the limit load.
    adds: f64,
    /// How long ago it was looked for, s.
    age: f64,
}

impl Default for Stop {
    fn default() -> Stop {
        Stop { force: 1.0, adds: 1.0, age: f64::MAX }
    }
}

/// How much of what it bears that way the airframe bears at a load factor:
/// up for a `way` of 1, down for -1; less than none at a load the other way.
fn borne(ac: &Aircraft, s: &State, load: f64, way: f64) -> f64 {
    let strain = strain(ac, s, load, 0.0, 0.0);
    strain.wings[0].max(strain.wings[1]).max(strain.flaps).copysign(load * way)
}

/// The share of the limit load that a stick has at the stop, that way.
fn goal(ac: &Aircraft, way: f64) -> f64 {
    let [up, down] = ac.structure.as_ref().map_or([1.0, -1.0], |limits| limits.load_factor);
    1.0 - SHORT * if way > 0.0 { 1.0 } else { up / -down }
}

impl Hand {
    /// `controls`, whose pitch a stick gave for a frame of `dt` seconds.
    pub fn softened(self, ac: &Aircraft, earth: &Earth, s: &State, controls: Controls, dt: f64) -> (Hand, Controls) {
        let (travel, way) = (controls.pitch.abs(), controls.pitch.signum());
        let held = if travel <= SOFT { 0.0 } else if self.way == way { self.held + dt } else { dt };
        let (hand, stop) = Hand { held, way, ..self }.stop(ac, earth, s, controls, goal(ac, way), dt);
        let within = travel.min(stop).min(travel * stop / SOFT);
        let meant = ((held - MEANT[0]) / MEANT[1]).clamp(0.0, 1.0);
        let past = ((travel - SOFT) / (1.0 - SOFT)).max(0.0) * meant;
        (hand, Controls { pitch: way * (within + (travel - within) * past), ..controls })
    }

    /// `controls`, whose pitch the keys gave, with no more of it than the
    /// airframe bears. In a flight in which no load breaks it, as they are.
    pub fn stopped(self, ac: &Aircraft, earth: &Earth, s: &State, controls: Controls, dt: f64) -> (Hand, Controls) {
        let way = controls.pitch.signum();
        let (hand, stop) = Hand { held: 0.0, way, ..self }.stop(ac, earth, s, controls, 1.0 - SHORT, dt);
        (hand, Controls { pitch: way * controls.pitch.abs().min(stop), ..controls })
    }

    /// The most force the way that `controls` has it, 0 to 1, that the
    /// airframe bears, to `goal` of its limit load; all of it with the pitch at
    /// rest.
    fn stop(mut self, ac: &Aircraft, earth: &Earth, s: &State, controls: Controls, goal: f64, dt: f64) -> (Hand, f64) {
        self.stops.iter_mut().for_each(|stop| stop.age += dt);
        if !earth.loads_break || s.crashed || controls.pitch == 0.0 {
            return (self, 1.0);
        }
        let way = self.way;
        let side = usize::from(way > 0.0);
        let last = self.stops[side];
        // Once a stick goes beyond it, it stays where it was.
        let good = if controls.pitch.abs() < GENTLE.0 { last.age < GENTLE.1 } else { self.held > MEANT[0] };
        if !good {
            self.stops[side] = looked(ac, earth, s, controls, way, goal, last);
        }
        (self, self.stops[side].force)
    }
}

/// The stop that way, from that of the last look.
fn looked(ac: &Aircraft, earth: &Earth, s: &State, controls: Controls, way: f64, goal: f64, before: Stop) -> Stop {
    // At most speeds the wing stalls first.
    let local = sim::geodesy::local(s.pos);
    let at = local.geodetic;
    let air = earth.weather.air(earth.altitude(at.lat, at.lon, at.height));
    let speed = (s.vel - earth.wind_near(&s.around, s.time, s.pos)).length();
    let load = 0.5 * air.density * speed * speed * ac.wing_area * MOST_LIFT / (sim::mass::properties(ac, s).mass * sim::atmosphere::G0);
    if borne(ac, s, load * way, way) < goal {
        return Stop { age: 0.0, ..Stop::default() };
    }
    let chord = ac.chord / speed;
    let dt = STEP * chord;
    let steps = ((THROW_TIME + HALF_PERIOD * chord) / dt) as usize;
    let earth = &Earth { loads_break: false, solids: &[], ..*earth };
    let ahead = |force: f64| {
        let held = Controls { pitch: way * force, ..controls };
        let (mut s, mut most, mut at) = (*s, f64::NEG_INFINITY, 0);
        for n in 0..steps {
            s = step(ac, earth, &s, &held, dt);
            let share = borne(ac, &s, s.load_factor, way);
            if share > most {
                (most, at) = (share, n);
            } else if n as f64 * dt > THROW_TIME && n - at > steps / 8 {
                break; // It is past its most.
            }
        }
        most
    };
    // The load is no straight line where the wing stalls or the speed is near
    // that of sound: each look goes on from the last along the line through
    // the two. Near its most, a load can grow as the force is eased, for the
    // tail lifts before the wing does: the force that gave the least is kept.
    let mut last = (before.force, ahead(before.force));
    let (mut best, mut adds) = (last, before.adds);
    for _ in 1..LOOKS {
        let force = f64::clamp(last.0 + (goal - last.1) / adds, 0.0, 1.0);
        if (goal - last.1).abs() < NEAR || (force - last.0).abs() < 1e-3 {
            break;
        }
        let next = (force, ahead(force));
        adds = f64::clamp((next.1 - last.1) / (next.0 - last.0), 0.3, 6.0);
        last = next;
        let over = |(_, share): (f64, f64)| (share - goal).abs();
        if over(last) < over(best) {
            best = last;
        }
    }
    let near = (goal - best.1).abs() < NEAR;
    let force = if near { f64::clamp(best.0 + (goal - best.1) / adds, 0.0, 1.0) } else { best.0 };
    Stop { force, adds, age: 0.0 }
}
