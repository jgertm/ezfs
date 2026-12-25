//! What is shown of a crash: time nearly stops, the colour goes, the
//! camera moves round the wreck, and after a moment the cause stands there
//! (`cause`).
//!
//! `Wreck` is how far that has come, in seconds of the player's time, and
//! everything here is a function of them. A flight steps through it as
//! through any other time, with fewer steps a frame (`flight::tick`): the
//! step of the simulation stays the same, and a record of the flight
//! replays. The numbers are chosen for the eye and the ear.

use glam::DQuat;
use serde::{Deserialize, Serialize};
use sim::{Aircraft, Earth};

use crate::cause::Met;
use crate::flight::{Camera, Flight};

/// A crash that is being shown.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wreck {
    /// How long it has been, s of the player's time.
    pub since: f64,
    /// The view before it, which a new start has again.
    pub camera: Camera,
}

/// How fast time runs in the end, of its pace, and how soon it does, s.
const SLOW: f64 = 0.2;
const SLOWS: f64 = 0.25;
/// How fast the camera goes round, rad/s, and how soon it does, s.
const TURNS: f64 = 0.12;
const STARTS: f64 = 1.5;
/// When it begins to come to rest, s, and how long that takes. While it
/// turns, however slowly, more frames are late (measured on a Steam Deck).
const RESTS: f64 = 5.0;
const RESTING: f64 = 5.0;
/// How soon the colour is gone, s.
const PALES: f64 = 0.7;
/// When the world begins to fade from hearing, s, how long that takes, and
/// how much of it goes.
const FADES: f64 = 0.4;
const FADING: f64 = 1.2;
const GONE: f64 = 0.92;
/// When the cause is there, s, and how soon in full: when the noise of the
/// crash is past, for the low hit comes with it.
const SAYS: f64 = 1.3;
const SAYING: f64 = 0.25;

/// How long the camera's exposure stays as it was, s: a fireball that is
/// past at once would else, in slow time, leave the picture black.
const DAZZLES: f64 = 3.0;

fn ramp(from: f64, over: f64, t: f64) -> f64 {
    let x = ((t - from) / over).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl Wreck {
    /// How fast time runs, of its pace.
    pub fn pace(&self) -> f64 {
        1.0 - (1.0 - SLOW) * ramp(0.0, SLOWS, self.since)
    }

    /// How much of the colour is gone, 0 to 1.
    pub fn pale(&self) -> f64 {
        ramp(0.0, PALES, self.since)
    }

    /// Whether the exposure waits for the fireball to be past.
    pub fn dazzles(&self) -> bool {
        self.since < DAZZLES
    }

    /// How fast the camera goes round it, rad/s, to the right.
    pub fn turns(&self) -> f64 {
        TURNS * (ramp(0.0, STARTS, self.since) - ramp(RESTS, RESTING, self.since))
    }

    /// How much of the world's sound is gone, 0 to 1.
    pub fn hush(&self) -> f64 {
        GONE * ramp(FADES, FADING, self.since)
    }

    /// How much of the cause is there, 0 to 1.
    pub fn says(&self) -> f64 {
        ramp(SAYS, SAYING, self.since)
    }
}

/// `flight` after a frame that `before` began, with its crash shown, if it
/// crashed in that frame. `fought`: what of Air Combat hit it in the frame
/// after `flown`, the state that the flight itself came to.
///
/// A crash that must not be shown so returns early here, by what the flight
/// was `before` it: it is not begun in a later frame either. So does that
/// of an aircraft that the FMS flies (`fms`): no player lost it.
pub fn after(ac: &Aircraft, earth: &Earth, before: &Flight, flown: &sim::State, flight: &Flight, fought: Option<Met>) -> Flight {
    let past = fought.map_or(flight.past, |met| flight.past.fought(ac, earth, (flown, &flight.state), met));
    let flight = Flight { past, ..*flight };
    if !flight.state.crashed || before.state.crashed || before.fms.engaged {
        return flight;
    }
    Flight { wreck: Some(Wreck { since: 0.0, camera: flight.camera }), camera: Camera::Chase, ..flight }
}

/// The flight as it is drawn. In slow time a frame is shorter than a step of
/// the simulation: a wreck is drawn where it is at the frame's own time, or
/// it would stand and jump.
pub fn drawn(flight: &Flight) -> Flight {
    if flight.wreck.is_none() {
        return *flight;
    }
    let (s, dt) = (&flight.state, flight.leftover);
    let att = (s.att * DQuat::from_scaled_axis(s.omega * dt)).normalize();
    Flight { state: sim::State { time: s.time + dt, pos: s.pos + s.vel * dt, att, ..*s }, utc: flight.utc + dt, ..*flight }
}
