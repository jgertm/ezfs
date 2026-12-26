//! A pilot who flies a helicopter by hand: from the speed over the ground
//! that is wanted to an attitude, and from the attitude to the cyclic.

use sim::steady::{Hold, steady};
use sim::{Aircraft, Controls, Earth, Geodetic, State, Telemetry};

use crate::Loop;

/// What the pilot wants.
#[derive(Clone, Copy, Debug)]
pub struct Wish {
    /// Speed over the ground along the heading and to its right, m/s.
    pub speed: [f64; 2],
    /// True heading, rad.
    pub heading: f64,
    pub lift: Lift,
}

/// What the left hand does.
#[derive(Clone, Copy, Debug)]
pub enum Lift {
    /// This climb, m/s.
    Climb(f64),
    /// The collective there, 0 down to 1 up.
    Collective(f64),
}

/// How far the hands and feet have come: each loop's sum is where the
/// control rests.
#[derive(Clone, Copy, Debug)]
pub struct Pilot {
    along: Loop,
    across: Loop,
    pitch: Loop,
    roll: Loop,
    yaw: Loop,
    lift: Loop,
    /// The collective, for a wish that names no other.
    held: f64,
}

/// How far the pilot leans to change the speed, rad.
const LEAN: f64 = 0.2;
/// How fast a hand moves the collective, 1/s.
const HAND: f64 = 1.0;

impl Pilot {
    /// From the controls and the attitude of a steady flight.
    pub fn new(c: &Controls, t: &Telemetry) -> Pilot {
        let hand = |sum: f64| Loop { sum, ..Loop::new(2.0, 0.6, -0.7, (-1.0, 1.0)) };
        Pilot {
            along: Loop { sum: t.pitch, ..Loop::new(-0.06, -0.006, 0.0, (-LEAN, LEAN)) },
            across: Loop { sum: t.roll, ..Loop::new(0.06, 0.006, 0.0, (-LEAN, LEAN)) },
            pitch: hand(c.pitch),
            roll: Loop { p: 1.2, d: -0.3, ..hand(c.roll) },
            yaw: Loop { sum: c.yaw, ..Loop::new(1.5, 0.6, -0.6, (-1.0, 1.0)) },
            lift: Loop { sum: c.throttle, ..Loop::new(0.10, 0.06, 0.0, (0.0, 1.0)) },
            held: c.throttle,
        }
    }

    /// The controls for a wish, one simulation step on.
    pub fn fly(&mut self, wish: &Wish, s: &State, t: &Telemetry) -> Controls {
        let north = sim::geodesy::local(s.pos).frame.conjugate() * s.vel;
        let (sin, cos) = t.heading.sin_cos();
        let (along, across) = (north.x * cos + north.y * sin, north.y * cos - north.x * sin);
        let pitch = self.along.output(wish.speed[0] - along, 0.0);
        let roll = self.across.output(wish.speed[1] - across, 0.0);
        let turn = (wish.heading - t.heading + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        let lift = match wish.lift {
            Lift::Climb(climb) => self.lift.output(climb - t.vertical_speed, 0.0),
            Lift::Collective(at) => {
                self.lift.sum = at;
                at
            }
        };
        self.held += (lift - self.held).clamp(-HAND * sim::DT, HAND * sim::DT);
        self.attitude(pitch, roll, turn, s, t)
    }

    /// The same at an attitude, rad, with a turn still to go, rad.
    pub fn attitude(&mut self, pitch: f64, roll: f64, turn: f64, s: &State, t: &Telemetry) -> Controls {
        Controls {
            pitch: self.pitch.output(pitch - t.pitch, s.omega.y),
            roll: self.roll.output(roll - t.roll, s.omega.x),
            yaw: self.yaw.output(turn.clamp(-0.4, 0.4), s.omega.z),
            throttle: self.held,
            ..Controls::held()
        }
    }

    /// The collective moved toward a place, at the hand's speed.
    pub fn collective(&mut self, at: f64) {
        self.held += (at - self.held).clamp(-HAND * sim::DT, HAND * sim::DT);
    }
}

/// The rotor's speed over the governed one.
pub fn turns(ac: &Aircraft, s: &State) -> f64 {
    ac.helicopter.as_ref().map_or(0.0, |h| s.rotors.speed / h.governed())
}

/// The engine's power in steady flight at a height, m, and a true airspeed,
/// climbing at a rate, m/s; and that flight. W.
pub fn power(ac: &Aircraft, earth: &Earth, height: f64, speed: f64, climb: f64) -> Option<(f64, State, Controls)> {
    let at = State::at(Geodetic { height, ..crate::site() }, 0.0, 0.0);
    let (s, c) = steady(ac, earth, &at, &Controls::default(), [speed, 0.0], Hold::Climb(climb))?;
    let torque = sim::rates(ac, earth, &s, &c).evaluation.rotors?.engine_torque;
    Some((torque * s.engine_speed, s, c))
}
