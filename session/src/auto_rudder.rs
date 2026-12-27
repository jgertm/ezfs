//! The automatic rudder: feet that hold the slip at zero while the pilot's
//! own are off the pedals. A setting, off by default.
//!
//! It pushes the pedals with a pilot's force (`Controls::yaw`), so that the
//! rudder goes as far as that force takes it (`sim::controls`), beside the
//! trim and the yaw damper of the aircraft. It has the pedals only
//!
//! - in the air, off the wheels;
//! - well above the stall at the load that the wing carries (`FAST`): with
//!   the slip held at zero a stalled wing drops more easily than with the
//!   feet off, and the stick held back then is a spin;
//! - with the pilot's feet off them (`FOOT`), and for a time after
//!   (`PAUSE`);
//! - with the autopilot off, which has its own rudder. A helicopter has none:
//!   its pedals hold a heading, not a slip.
//!
//! It lets go of them in `DOWN` seconds, and takes them again in `UP`. Where
//! the wing nears the stall, the steady force against the propeller goes in
//! `UP` too: gone at once, in the pull, it would swing the nose, and that is
//! how a PC-21 spins.

use glam::DVec3;
use serde::{Deserialize, Serialize};
use sim::{Aircraft, Controls, Earth, State};

/// A slip is held as if the fin were so much stiffer, with so much more
/// damping, a share of the critical, and the force that a slip which lasts
/// asks for grows so fast, a share of the frequency at which the nose swings:
/// choices. How much force that is comes from the aircraft where it flies
/// (`Feel`): the same force that hardly moves the rudder of an F4U at speed
/// has a 172 swing from side to side.
const STIFFER: f64 = 1.0;
const DAMPED: f64 = 0.5;
const TRIMMED: f64 = 0.5;

/// Over what time the slip's change is taken, s.
const LAG: f64 = 0.1;

/// How often the feel is measured, s, the force it is measured with, a share
/// of a pilot's, and the slip, rad.
const MEASURE: f64 = 0.25;
const PROBE: f64 = 0.05;
const PROBE_SLIP: f64 = 0.02;
/// The least that is taken for each, as a rudder that is gone has none: rad/s^2
/// for all of the force, and 1/s^2.
const LEAST: [f64; 2] = [0.05, 0.25];

/// The speeds, in stall speeds at the load factor flown, from which it begins
/// to have the pedals and at which it has them: choices.
const FAST: [f64; 2] = [1.3, 1.5];
/// The share of the wing's flow that is attached below which it has none of
/// them, and all of them: what the speed does not tell of a wing at its limit
/// (`State::attached`).
const ATTACHED: [f64; 2] = [0.8, 0.95];

/// A foot on the pedals: more of a pilot's force than this. A stick's twist
/// gives none within its dead zone, and less than this just out of it.
const FOOT: f64 = 0.02;

/// How long after the feet, the wheels or the autopilot it waits, and in what
/// time it takes the pedals and lets go of them, s: choices.
const PAUSE: f64 = 1.0;
const UP: f64 = 2.0;
const DOWN: f64 = 0.2;

/// How the nose answers, measured on the model where it flies.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Feel {
    /// The yaw acceleration that all of a pilot's force gives, rad/s^2, and
    /// that a slip gives, 1/s^2.
    force: f64,
    slip: f64,
    /// When it was measured, s of the flight.
    at: f64,
}

impl Feel {
    fn measured(ac: &Aircraft, earth: &Earth, s: &State, controls: &Controls, speed: f64) -> Feel {
        let turning = |s: &State, c: &Controls| sim::rates(ac, earth, s, c).angular_acceleration.z;
        let now = turning(s, controls);
        // Toward the middle: beyond the stop it moves nothing.
        let probe = if controls.yaw > 0.0 { -PROBE } else { PROBE };
        let force = (turning(s, &Controls { yaw: controls.yaw + probe, ..*controls }) - now) / probe;
        let sideways = s.att * DVec3::Y * (speed * PROBE_SLIP);
        let slip = (turning(&State { vel: s.vel + sideways, ..*s }, controls) - now) / PROBE_SLIP;
        Feel { force: force.max(LEAST[0]), slip: slip.max(LEAST[1]), at: s.time }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoRudder {
    /// The setting (`set`).
    on: bool,
    /// How much of the pedals it has, 0 to 1.
    share: f64,
    /// The same for the force that it has learned (`sum`).
    held: f64,
    /// The force that holds a slip which would last, a share of a pilot's.
    sum: f64,
    /// How long nothing else has had the pedals, s.
    free: f64,
    /// The slip `LAG` ago, rad.
    late: f64,
    feel: Option<Feel>,
}

/// Where `x` is between two values, 0 to 1.
fn between([from, to]: [f64; 2], x: f64) -> f64 {
    ((x - from) / (to - from)).clamp(0.0, 1.0)
}

/// How much of the pedals the wing leaves to it: `stall` is the stall speed at
/// one g, an equivalent airspeed, m/s, None while it is not known.
fn margin(ac: &Aircraft, s: &State, air: &sim::aero::AirData, stall: Option<f64>) -> f64 {
    let Some(stall) = stall else { return 0.0 };
    let speed = sim::aero::equivalent_airspeed(air) / (stall * s.load_factor.abs().max(1.0).sqrt());
    let (area, attached) = ac
        .strips
        .iter()
        .zip(&s.attached)
        .filter(|(strip, _)| strip.main)
        .fold((0.0, 0.0), |(area, sum), (strip, f)| (area + strip.area, sum + strip.area * f));
    between(FAST, speed).min(between(ATTACHED, attached / area))
}

impl AutoRudder {
    /// With the setting as the player has it.
    pub fn set(self, on: bool) -> AutoRudder {
        AutoRudder { on, ..self }
    }

    pub fn on(&self) -> bool {
        self.on
    }

    /// Before a step of `dt`: `controls` with its force on the pedals added,
    /// and itself after it. `rolls`: the wheels are on the ground.
    pub fn fly(self, ac: &Aircraft, earth: &Earth, s: &State, controls: Controls, stall: Option<f64>, rolls: bool, dt: f64) -> (AutoRudder, Controls) {
        if !self.on || ac.helicopter.is_some() {
            return (AutoRudder { on: self.on, ..AutoRudder::default() }, controls);
        }
        let taken = rolls || s.crashed || controls.yaw.abs() > FOOT;
        let free = if taken { 0.0 } else { self.free + dt };
        let air = sim::aero::air_at(ac, earth, s, &sim::geodesy::local(s.pos));
        let goal = if free > PAUSE { margin(ac, s, &air, stall) } else { 0.0 };
        let share = self.share + (goal - self.share).clamp(-dt / DOWN, dt / UP);
        let held = if taken { share } else { (self.held - dt / UP).max(share) };
        if held <= 0.0 {
            return (AutoRudder { on: true, free, late: air.beta, ..AutoRudder::default() }, controls);
        }
        let feel = self.feel.filter(|f| s.time - f.at < MEASURE - 1e-9).unwrap_or_else(|| Feel::measured(ac, earth, s, &self.with(controls, share, held, 0.0), air.tas));
        let swings = feel.slip.sqrt();
        let changes = (air.beta - self.late) / LAG;
        let late = self.late + (air.beta - self.late) * (dt / LAG).min(1.0);
        let asked = |angular: f64| angular / feel.force;
        let force = asked(STIFFER * feel.slip * air.beta + 2.0 * DAMPED * swings * changes);
        let sum = (self.sum + share * asked(TRIMMED * swings * feel.slip * air.beta) * dt).clamp(-1.0, 1.0);
        (AutoRudder { share, held, sum, free, late, feel: Some(feel), ..self }, self.with(controls, share, held, force))
    }

    /// The controls with its share of the force that holds the slip, `force`
    /// more than the slip that lasts asks for.
    fn with(&self, controls: Controls, share: f64, held: f64, force: f64) -> Controls {
        Controls { yaw: (controls.yaw + (held * self.sum + share * force).clamp(-1.0, 1.0)).clamp(-1.0, 1.0), ..controls }
    }

    /// The autopilot has the pedals.
    pub fn off(self) -> AutoRudder {
        AutoRudder { on: self.on, ..AutoRudder::default() }
    }
}
