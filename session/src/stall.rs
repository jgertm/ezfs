//! The aircraft's stall speed at each position of its flaps, found on its own
//! model: what the autothrottle and the FMS keep a margin above. Nothing is
//! tabulated for an aircraft.
//!
//! The greatest lift coefficient takes hundreds of evaluations of the
//! model, so a flight finds it an evaluation at a time (`Solve`).

use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};
use sim::geodesy::Geodetic;
use sim::{Aircraft, Controls, Earth, State};

/// The speed it is found at, m/s, and the height, clear of the ground, m.
const SPEED: f64 = 70.0;
const HEIGHT: f64 = 1000.0;
/// The angles of attack it is looked for at, degrees: slats, which come out
/// with the flaps, carry a wing farther.
const FROM: i32 = 8;
const MOST: i32 = 22;
const MOST_SLATS: i32 = 30;
/// How many seconds an angle is held for the flow about it to be steady.
const HELD: u32 = 12;

/// The most detents of a flap lever: the 737's has nine.
const DETENTS: usize = 12;

/// How many detents the flap lever has: one in an aircraft without flaps.
pub fn detents(ac: &Aircraft) -> usize {
    if !ac.description.flaps.contains_key(&sim::aircraft::Input::Flap) {
        return 1;
    }
    match ac.description.flap_positions.len() {
        0 => 4,
        n => n.min(DETENTS),
    }
}

/// The flap lever at a detent, from up, 0 to 1 (`Aircraft::flap_positions`).
pub fn detent(ac: &Aircraft, i: usize) -> f64 {
    ac.description.flap_positions.get(i).map_or(i as f64 / 3.0, |p| p.at)
}

/// The search for the greatest lift coefficient at one detent, before the
/// flow parts from half the wing with the engine idle: over the angles of
/// attack, each held until the flow about it is steady, less what the tail
/// gives up to hold the nose there. The T-38A lifts more beyond, but only
/// sinking.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Search {
    flaps: f64,
    degrees: i32,
    held: u32,
    state: State,
    most: f64,
}

/// What a step of a search leaves.
enum Next {
    On(Search),
    Found(f64),
}

impl Search {
    fn at(ac: &Aircraft, flaps: f64, degrees: i32, most: f64) -> Search {
        let controls = Controls { flaps, ..Controls::default() };
        let level = State::at(Geodetic { lat: 0.0, lon: 0.0, height: HEIGHT }, 0.0, SPEED).airborne(ac, &controls);
        Search { flaps, degrees, held: 0, state: State { att: level.att * DQuat::from_rotation_y((degrees as f64).to_radians()), ..level }, most }
    }

    /// One evaluation of the model further on.
    fn advance(self, ac: &Aircraft) -> Next {
        let controls = Controls { flaps: self.flaps, ..Controls::default() };
        let r = sim::rates(ac, &Earth::SMOOTH, &self.state, &controls);
        if self.held < HELD {
            return Next::On(Search { state: sim::dynamics::relaxed(ac, &self.state, &r.evaluation, 1.0), held: self.held + 1, ..self });
        }
        let wing = || ac.strips.iter().zip(&self.state.attached).filter(|(strip, _)| strip.main);
        let attached = wing().map(|(_, attached)| attached).sum::<f64>() / wing().count() as f64;
        if attached < 0.5 {
            return Next::Found(coefficient(ac, self.most));
        }
        let gravity = sim::geodesy::ned_frame(0.0, 0.0) * DVec3::Z * sim::atmosphere::G0;
        let tail = ac.strips.iter().map(|strip| -strip.at.x).fold(0.0, f64::max);
        let lift = (r.acceleration - gravity).dot(self.state.pos.normalize()) + r.evaluation.loads.moment.y.min(0.0) / tail / ac.mass;
        let most = self.most.max(lift);
        if self.degrees < if ac.slats(&self.state) != [0.0; 2] || ac.description.free_slats.is_some() { MOST_SLATS } else { MOST } {
            Next::On(Search::at(ac, self.flaps, self.degrees + 1, most))
        } else {
            Next::Found(coefficient(ac, most))
        }
    }
}

/// The lift coefficient of an acceleration up at the search's speed.
fn coefficient(ac: &Aircraft, up: f64) -> f64 {
    ac.mass * up / (0.5 * Earth::SMOOTH.weather.air(HEIGHT).density * SPEED * SPEED * ac.wing_area)
}

/// The greatest lift coefficient with the flaps at `flaps`, at once.
pub fn greatest_lift(ac: &Aircraft, flaps: f64) -> f64 {
    let mut search = Search::at(ac, flaps, FROM, 0.0);
    loop {
        match search.advance(ac) {
            Next::On(on) => search = on,
            Next::Found(lift) => return lift,
        }
    }
}

/// The greatest lift coefficients at the flap lever's detents, being found:
/// plain data, a flight's.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Solve {
    /// None of those not found yet.
    lift: [Option<f64>; DETENTS],
    /// The detent looked at now. A saved flight has it too, or its limits
    /// would come at another time than in the flight itself.
    search: Option<(usize, Search)>,
}

impl Solve {
    /// One evaluation of the model further on; nothing once all is found.
    /// The detents nearest to `flaps` come first.
    pub fn advance(self, ac: &Aircraft, flaps: f64) -> Solve {
        let next = || {
            let off = |i: &usize| (detent(ac, *i) - flaps).abs();
            let i = (0..detents(ac)).filter(|&i| self.lift[i].is_none()).min_by(|a, b| off(a).total_cmp(&off(b)))?;
            Some((i, Search::at(ac, detent(ac, i), FROM, 0.0)))
        };
        let Some((i, search)) = self.search.or_else(next) else { return self };
        match search.advance(ac) {
            Next::On(on) => Solve { search: Some((i, on)), ..self },
            Next::Found(lift) => {
                let mut found = Solve { search: None, ..self };
                found.lift[i] = Some(lift);
                found
            }
        }
    }

    /// All of it, at once.
    pub fn all(ac: &Aircraft) -> Solve {
        let mut solve = Solve::default();
        for i in 0..detents(ac) {
            solve.lift[i] = Some(greatest_lift(ac, detent(ac, i)));
        }
        solve
    }

    /// The stall speed at one g and a mass, kg, with the flaps at `flaps`,
    /// once it is known: an equivalent airspeed, m/s.
    pub fn speed(&self, ac: &Aircraft, mass: f64, flaps: f64) -> Option<f64> {
        let last = detents(ac) - 1;
        let above = (0..=last).find(|&i| detent(ac, i) >= flaps - 1e-9).unwrap_or(last);
        let upper = self.lift[above]?;
        let lift = match above.checked_sub(1).map(|i| (detent(ac, i), detent(ac, above), i)) {
            Some((from, to, below)) if flaps < to - 1e-9 => {
                let lower = self.lift[below]?;
                lower + (upper - lower) * (flaps - from) / (to - from)
            }
            _ => upper,
        };
        Some((mass * sim::atmosphere::G0 / (0.5 * sim::atmosphere::SEA_LEVEL_DENSITY * ac.wing_area * lift)).sqrt())
    }
}
