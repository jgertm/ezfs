//! Steady flight of a helicopter: the attitude, the controls and the power
//! with which it hovers, cruises, climbs or autorotates without a change.

use glam::{DQuat, DVec3, EulerRot};

use crate::aircraft::Aircraft;
use crate::earth::Earth;
use crate::helicopter::Helicopter;
use crate::state::{Controls, N, State, solve};

/// What is held.
#[derive(Clone, Copy, Debug)]
pub enum Hold {
    /// The rotors at the governed speed by the engine, and this climb, m/s.
    Climb(f64),
    /// The engine stopped, with the collective here.
    Collective(f64),
}

/// The accelerations, m/s^2 and rad/s^2, below which it is steady.
const STEADY: f64 = 1e-4;

/// How far each unknown is moved to see what it does, and how far at most in
/// a round: the cyclic aft and right and the pedal, as inputs; pitch and
/// roll, rad; and by what is held the collective and the throttle's opening,
/// or the climb, m/s, and the rotor's speed, rad/s.
const NUDGE: f64 = 1e-4;
const STRIDE: [f64; N] = [0.2, 0.2, 0.3, 0.05, 0.05, 0.1, 0.2];
const STRIDE_OFF: [f64; N] = [0.2, 0.2, 0.3, 0.05, 0.05, 1.5, 2.0];

/// The rounds after which there is none.
const ROUNDS: u32 = 60;

/// The search for a steady flight, a round of Newton's method at a time:
/// plain data.
#[derive(Clone, Copy, Debug)]
pub struct Search {
    controls: Controls,
    /// Along the heading and to the right of it over the earth, m/s.
    speed: [f64; 2],
    hold: Hold,
    heading: f64,
    x: [f64; N],
    /// The state with what the air moves settled, near `x`.
    base: State,
    rounds: u32,
    found: Option<Option<(State, Controls)>>,
}

/// Steady flight from `s`, over its ground at its height and heading, at
/// `speed` along the heading and `drift` to the right of it over the earth,
/// m/s; with the controls that hold it, by position from the trims of `c`.
/// None if there is none, or if `ac` is not a helicopter.
pub fn steady(ac: &Aircraft, earth: &Earth, s: &State, c: &Controls, speed: [f64; 2], hold: Hold) -> Option<(State, Controls)> {
    let mut search = Search::start(s, c, speed, hold);
    loop {
        if let Some(found) = search.outcome() {
            return found;
        }
        search = search.advance(ac, earth);
    }
}

impl Search {
    /// As `steady`, nothing searched yet.
    pub fn start(s: &State, c: &Controls, speed: [f64; 2], hold: Hold) -> Search {
        let local = geodesy::local(s.pos);
        let controls = Controls { cutoff: matches!(hold, Hold::Collective(_)), trim: 0.0, roll_trim: 0.0, yaw_trim: 0.0, by_position: true, ..*c };
        let x = match hold {
            Hold::Climb(_) => [0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 0.7],
            Hold::Collective(_) => [0.0, 0.0, 0.3, 0.0, 0.0, -8.0, f64::NAN],
        };
        Search { controls, speed, hold, heading: (local.frame.conjugate() * s.att).to_euler(EulerRot::ZYX).0, x, base: *s, rounds: 0, found: None }
    }

    /// The flight and its controls, or that there is none, once it is known.
    pub fn outcome(&self) -> Option<Option<(State, Controls)>> {
        self.found
    }

    /// The flight at the unknowns `x`.
    fn pose(&self, h: &Helicopter, x: &[f64; N]) -> (State, Controls) {
        let local = geodesy::local(self.base.pos);
        let (climb, collective, turning, grip) = match self.hold {
            Hold::Climb(climb) => (climb, x[5], h.governed(), x[6] - h.opening(0.0, x[5])),
            Hold::Collective(at) => (x[5], at, x[6], -1.0),
        };
        let att = local.frame * DQuat::from_euler(EulerRot::ZYX, self.heading, x[3], x[4]);
        let vel = local.frame * (DQuat::from_rotation_z(self.heading) * DVec3::new(self.speed[0], self.speed[1], -climb));
        let state = State {
            att,
            vel,
            omega: DVec3::ZERO,
            engine_speed: if matches!(self.hold, Hold::Climb(_)) { h.description.throttle.speed } else { 0.0 },
            rotors: crate::helicopter::Rotors { speed: turning, grip, ..self.base.rotors },
            ..self.base
        };
        (state, Controls { pitch: x[0], roll: x[1], yaw: x[2], throttle: collective, ..self.controls })
    }

    /// The same with what the air moves settled: it is fast beside the flight.
    fn settled(&self, ac: &Aircraft, earth: &Earth, h: &Helicopter, x: &[f64; N], steps: usize) -> (State, Controls) {
        let (start, controls) = self.pose(h, x);
        let end = (0..steps).fold(start, |s, _| {
            let e = crate::dynamics::rates(ac, earth, &s, &controls).evaluation;
            crate::dynamics::relaxed(ac, &s, &e, 0.02)
        });
        (end, controls)
    }

    /// One round further on.
    pub fn advance(mut self, ac: &Aircraft, earth: &Earth) -> Search {
        let Some(h) = &ac.helicopter else { return Search { found: Some(None), ..self } };
        if self.found.is_some() {
            return self;
        }
        let earth = &earth.steady(self.base.pos);
        let left = |(s, c): &(State, Controls)| {
            let r = crate::dynamics::rates(ac, earth, s, c);
            let (a, w) = (s.att.conjugate() * r.acceleration, r.angular_acceleration);
            [a.x, a.y, a.z, w.x, w.y, w.z, r.evaluation.rotors.map_or(0.0, |t| t.acceleration)]
        };
        let powered = matches!(self.hold, Hold::Climb(_));
        if self.rounds == 0 {
            self.x[6] = if powered { self.x[6] } else { h.governed() };
            self.base = self.settled(ac, earth, h, &self.x, 100).0;
        }
        self.rounds += 1;
        let now = self.settled(ac, earth, h, &self.x, 60);
        self.base = now.0;
        let r = left(&now);
        if r.iter().all(|v| v.abs() < STEADY) {
            return Search { found: Some(Some(self.settled(ac, earth, h, &self.x, 200))), ..self };
        }
        let mut jacobian = [[0.0; N]; N];
        for j in 0..N {
            let mut moved = self.x;
            moved[j] += NUDGE;
            let column = left(&self.settled(ac, earth, h, &moved, 60));
            for i in 0..N {
                jacobian[i][j] = (column[i] - r[i]) / NUDGE;
            }
        }
        let none = Search { found: Some(None), ..self };
        let Some(dx) = solve(jacobian, r) else { return none };
        let stride = if powered { STRIDE } else { STRIDE_OFF };
        let scale = (0..N).map(|i| stride[i] / dx[i].abs().max(1e-12)).fold(1.0, f64::min);
        self.x = std::array::from_fn(|i| self.x[i] - scale * dx[i]);
        if powered {
            // Beyond its stops the throttle does nothing.
            self.x[6] = self.x[6].clamp(0.02, 0.99);
        }
        let lost = self.x.iter().any(|v| !v.is_finite()) || self.x[..3].iter().any(|v| v.abs() > 1.5) || powered && !(-0.5..1.5).contains(&self.x[5]);
        if lost || self.rounds == ROUNDS { none } else { self }
    }
}
