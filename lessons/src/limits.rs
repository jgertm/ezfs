//! What an aircraft can do in a fight, from its own model: the speeds, the
//! loads and the turns that the lessons are laid out by. Nothing here is a
//! number for a type.

use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};
use sim::atmosphere::{G0, SEA_LEVEL_DENSITY};
use sim::geodesy::{self, Geodetic};
use sim::{Aircraft, Controls, Earth, State};

/// The most load factor a lesson asks a pilot for: a choice, less than an
/// ace among the enemies pulls (`combat::enemy`).
const PILOT: f64 = 6.0;

/// The share of the airframe's limit load that is used.
const SPARES: f64 = 0.9;

/// How many times over the flow about the wing is let settle.
const SETTLES: usize = 8;

/// An aircraft at a height, all speeds true, m/s.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    /// It stalls at one g.
    pub stall: f64,
    /// The load factor of a hard turn, and the least speed that gives it:
    /// the corner speed, of the quickest turn.
    pub load: f64,
    pub corner: f64,
    /// The quickest turn that full power holds, level.
    pub sustained: Turn,
    /// The most speed that a lesson has the player fly at.
    pub fast: f64,
    /// The airspeed that the instruments show, as a share of the true one.
    pub indicated: f64,
}

/// A level turn: its true airspeed, m/s, and its load factor.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Turn {
    pub speed: f64,
    pub load: f64,
}

impl Turn {
    /// rad/s.
    pub fn rate(self) -> f64 {
        G0 * (self.load * self.load - 1.0).max(0.0).sqrt() / self.speed
    }

    /// m.
    pub fn radius(self) -> f64 {
        self.speed / self.rate().max(1e-3)
    }
}

/// The aircraft level at a height and a speed, at full power, the engine
/// turning steadily.
fn powered(ac: &Aircraft, earth: &Earth, at: Geodetic, speed: f64) -> State {
    let level = State::at(at, 0.0, speed).airborne(ac, &full(ac));
    let Some(governor) = ac.rotor.governor else { return level };
    // Coarser blades take more of the engine: those that keep its speed.
    let (mut fine, mut coarse) = (governor.low_stop(false, 1.0), governor.travel);
    let mut s = level;
    for _ in 0..12 {
        s = settled(ac, earth, State { blade_pitch: 0.5 * (fine + coarse), ..s }, 3);
        if sim::rates(ac, earth, &s, &full(ac)).shaft_acceleration > 0.0 { fine = s.blade_pitch } else { coarse = s.blade_pitch }
    }
    s
}

fn full(ac: &Aircraft) -> Controls {
    Controls { throttle: 1.0, gear: if ac.gear_time.is_some() { 1.0 } else { 0.0 }, ..Controls::default() }
}

/// The flow about it steady, with it held where it is.
fn settled(ac: &Aircraft, earth: &Earth, s: State, times: usize) -> State {
    (0..times).fold(s, |s, _| State { blade_pitch: s.blade_pitch, ..sim::dynamics::relaxed(ac, &s, &sim::rates(ac, earth, &s, &full(ac)).evaluation, 1.0) })
}

/// With its wing at an angle of attack: the load factor, and the
/// acceleration along the path in a level turn, m/s^2.
fn pulled(ac: &Aircraft, earth: &Earth, level: &State, alpha: f64) -> (f64, f64) {
    let s = settled(ac, earth, State { att: level.att * DQuat::from_rotation_y(alpha), ..*level }, SETTLES);
    let r = sim::rates(ac, earth, &s, &full(ac));
    (r.acceleration.dot(level.att * DVec3::NEG_Z) / G0 + 1.0, r.acceleration.dot(level.att * DVec3::X))
}

/// The load factor that full power holds in a level turn at a speed: 1 or
/// less where there is none.
fn held(ac: &Aircraft, earth: &Earth, at: Geodetic, speed: f64, most: f64) -> f64 {
    let level = powered(ac, earth, at, speed);
    let (mut low, mut high) = (0.0f64, 14f64.to_radians());
    for _ in 0..7 {
        let mid = 0.5 * (low + high);
        let (load, along) = pulled(ac, earth, &level, mid);
        if along > 0.0 && load < most { low = mid } else { high = mid }
    }
    pulled(ac, earth, &level, low).0.min(most)
}

impl Limits {
    pub fn of(ac: &Aircraft, earth: &Earth, at: Geodetic) -> Limits {
        let earth = &Earth { loads_break: false, solids: &[], ..*earth };
        let density = earth.weather.air(earth.altitude(at.lat, at.lon, at.height)).density;
        let limit = ac.structure.as_ref().map_or(PILOT, |s| s.load_factor[0] * (s.mass / ac.mass).min(1.0));
        let load = (SPARES * limit).min(PILOT);
        let stall = session::flight::stall_speed(ac) * (SEA_LEVEL_DENSITY / density).sqrt();
        let corner = stall * load.sqrt();
        let turns = (0..10).map(|i| {
            let speed = stall * (1.15 + 0.15 * i as f64);
            let most = load.min(0.9 * (speed / stall).powi(2));
            Turn { speed, load: held(ac, earth, at, speed, most) }
        });
        let sustained = turns.max_by(|a, b| a.rate().total_cmp(&b.rate())).expect("turns");
        let never = ac.structure.as_ref().map_or(f64::INFINITY, |s| s.never_exceed * (SEA_LEVEL_DENSITY / density).sqrt());
        Limits { stall, load, corner, sustained, fast: (0.85 * never).min(1.25 * corner), indicated: (density / SEA_LEVEL_DENSITY).sqrt() }
    }
}

/// The place `ahead`, `right` and `up`, m, of one in the air on a heading.
pub fn beside(at: Geodetic, heading: f64, [ahead, right, up]: [f64; 3]) -> Geodetic {
    let (sin, cos) = heading.sin_cos();
    let place = geodesy::local(geodesy::to_ecef(at)).offset(DVec3::new(ahead * cos - right * sin, ahead * sin + right * cos, 0.0));
    Geodetic { height: at.height + up, ..place }
}
