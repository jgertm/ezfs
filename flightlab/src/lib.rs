//! Flight model tests and the model calibration tool use these scripted flights and measurements.
//!
//! - `reference` reads an aircraft's published data (`reference/*.toml`).
//! - `trim` finds steady flight: the attitude, controls and power at
//!   which nothing accelerates.
//! - `fly` runs the simulation with a pilot, a function from what the
//!   pilot sees to the controls.
//! - `measure` holds the manoeuvres a handbook's figures come from
//!   (a stall, a climb, a take-off), each returning the figure.
//! - `transport` has the speeds, the field lengths and the handling
//!   of a transport with two jets (14 CFR 25).
//! - `lateral` flies an aircraft hands off, breaks its rolling and
//!   yawing moments down by source, and rigs its trim tabs.
//!
//! Everything flies over an earth with no terrain: a level plain at a
//! chosen pressure altitude, on a day a chosen amount warmer than
//! standard, with no wind.

pub mod fitting;
pub mod hover;
pub mod lateral;
pub mod light;
pub mod measure;
pub mod reference;
pub mod transport;
pub mod trim;

use sim::{Aircraft, Controls, DT, Earth, Geodetic, State, Telemetry, step, telemetry};

pub const KNOT: f64 = 1852.0 / 3600.0;
pub const FOOT: f64 = 0.3048;
pub const POUND: f64 = 0.453_592_37;
pub const NAUTICAL_MILE: f64 = 1852.0;
/// A US gallon of aviation gasoline, kg: the handbooks' 6 lb.
pub const GALLON_AVGAS: f64 = 6.0 * POUND;
pub const FEET_PER_MINUTE: f64 = FOOT / 60.0;

/// Where the flights happen: Palo Alto's latitude and longitude.
pub fn site() -> Geodetic {
    Geodetic::from_degrees(37.4585, -122.1120, 0.0)
}

/// The air and the ground for a flight: a plain at `elevation` metres
/// (which with standard pressure is its pressure altitude), on a day
/// `temperature_offset` kelvin warmer than standard.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Day {
    pub elevation: f64,
    pub temperature_offset: f64,
}

impl Day {
    pub const STANDARD: Day = Day { elevation: 0.0, temperature_offset: 0.0 };

    /// A handbook's "pressure altitude (ft) and outside air temperature
    /// (C)".
    pub fn at_temperature(pressure_altitude_ft: f64, celsius: f64) -> Day {
        let elevation = pressure_altitude_ft * FOOT;
        let standard = sim::atmosphere::air(elevation, 0.0).temperature - 273.15;
        Day { elevation, temperature_offset: celsius - standard }
    }

    /// Calls `f` with this day's earth.
    pub fn earth<R>(&self, f: impl FnOnce(&Earth) -> R) -> R {
        let elevation = self.elevation;
        let ground = move |_: f64, _: f64| elevation;
        f(&Earth { ground: &ground, sea_level: &sim::earth::ellipsoid, weather: sim::atmosphere::Weather { temperature_offset: self.temperature_offset, ..sim::atmosphere::Weather::STANDARD }, ..Earth::SMOOTH })
    }
}

/// Reads a built flight model file.
pub fn load(path: &str) -> Aircraft {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    Aircraft::from_json(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// One moment of a flight, as recorded.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub state: State,
    pub telemetry: Telemetry,
    pub controls: Controls,
}

/// Flies for `duration` seconds, asking `pilot` for controls every step.
/// Returns the final state and a record of every `every`th step.
pub fn fly(
    ac: &Aircraft,
    earth: &Earth,
    start: State,
    duration: f64,
    every: usize,
    mut pilot: impl FnMut(&State, &Telemetry) -> Controls,
) -> (State, Vec<Sample>) {
    let steps = (duration / DT).round() as usize;
    let mut trace = Vec::with_capacity(steps / every.max(1) + 1);
    let mut s = start;
    for i in 0..steps {
        let t = telemetry(ac, earth, &s);
        let c = pilot(&s, &t);
        if i % every.max(1) == 0 {
            trace.push(Sample { state: s, telemetry: t, controls: c });
        }
        s = step(ac, earth, &s, &c, DT);
    }
    (s, trace)
}

/// How far `to` is from `from` over the ground, m, along a true heading
/// and to its right, in the tangent plane at `from`.
pub fn ground_track(from: &State, to: &State, heading: f64) -> (f64, f64) {
    let ned = sim::geodesy::local(from.pos).frame.conjugate() * (to.pos - from.pos);
    let (sin, cos) = heading.sin_cos();
    (ned.x * cos + ned.y * sin, ned.y * cos - ned.x * sin)
}

/// A proportional-integral-derivative loop for scripted pilots.
#[derive(Clone, Copy, Debug)]
pub struct Loop {
    pub p: f64,
    pub i: f64,
    pub d: f64,
    /// The integrator's contribution so far.
    pub sum: f64,
    pub limit: (f64, f64),
}

impl Loop {
    pub fn new(p: f64, i: f64, d: f64, limit: (f64, f64)) -> Loop {
        Loop { p, i, d, sum: 0.0, limit }
    }

    /// Output for an error and its rate, one simulation step on. The
    /// integrator holds while the output is on a limit.
    pub fn output(&mut self, error: f64, rate: f64) -> f64 {
        let raw = self.p * error + self.d * rate + self.sum;
        let out = raw.clamp(self.limit.0, self.limit.1);
        if raw == out || (raw - out) * error < 0.0 {
            self.sum += self.i * error * DT;
        }
        out
    }
}

/// A pilot's feet and aileron hand: wings level and no sideslip.
#[derive(Clone, Copy, Debug)]
pub struct Straight {
    pub roll: Loop,
    pub yaw: Loop,
    pub heading: f64,
}

impl Straight {
    /// Starting from the aileron and rudder of a trimmed flight.
    pub fn new(c: &Controls, heading: f64) -> Straight {
        Straight {
            roll: Loop { sum: c.roll, ..Loop::new(1.5, 0.5, -0.4, (-1.0, 1.0)) },
            yaw: Loop { sum: c.yaw, ..Loop::new(2.0, 1.0, 0.0, (-1.0, 1.0)) },
            heading,
        }
    }

    /// (roll, yaw) controls.
    pub fn fly(&mut self, s: &State, t: &Telemetry) -> (f64, f64) {
        let off = (self.heading - t.heading + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
            - std::f64::consts::PI;
        let bank = (1.0 * off).clamp(-0.25, 0.25);
        (self.roll.output(bank - t.roll, s.omega.x), self.yaw.output(t.beta, 0.0))
    }
}
