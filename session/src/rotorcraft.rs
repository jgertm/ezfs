//! A helicopter's hands: what the keys, the pad and the Aircraft Actions
//! list do to its cyclic, its collective and its throttle. Pure.
//!
//! | Input | Moves |
//! |---|---|
//! | Pitch, roll | the cyclic, from where it rests to its stops |
//! | Yaw | the pedals, the same |
//! | Throttle | the collective, which stays where it is put |
//! | Trims | where the cyclic and the pedals rest |
//! | Trim for level flight | the cyclic rests where it is now |
//! | Flaps up and down | the twist grip: open and closed, or steps of it with the governor off |

use serde::{Deserialize, Serialize};
use sim::{Aircraft, Controls, State};

use crate::flight::Flight;

/// The twist grip closed (`sim::helicopter::Rotors::grip`).
pub const CLOSED: f64 = -1.0;

/// A step of the twist grip with the governor off.
const STEP: f64 = 0.02;

/// How near its middle a stick has come back, once the cyclic was told to
/// rest where it was.
const BACK: f64 = 0.02;

/// The cyclic has a new rest, and the stick has not come back since: what it
/// still says counts for nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rests {
    pub pitch: bool,
    pub roll: bool,
}

/// The controls as the hands have them, a frame on.
pub fn hands(rests: Rests, ac: &Aircraft, s: &State, c: Controls) -> (Rests, Controls) {
    let Some(h) = &ac.helicopter else { return (rests, c) };
    let rests = Rests { pitch: rests.pitch && c.pitch.abs() > BACK, roll: rests.roll && c.roll.abs() > BACK };
    let governs = !c.governor_off && s.engine_speed > h.description.throttle.active * h.description.throttle.speed;
    let grip = match c.grip {
        // The hand lets go where the governor works.
        Some(at) if at > CLOSED && governs => None,
        at => at,
    };
    let c = Controls { pitch: if rests.pitch { 0.0 } else { c.pitch }, roll: if rests.roll { 0.0 } else { c.roll }, grip, ..c };
    (rests, c)
}

/// The cyclic rests from now on where it is.
pub fn rested(flight: &Flight) -> Flight {
    let at = flight.state.rotors.cyclic;
    let controls = Controls { trim: -at.x, roll_trim: at.y, ..flight.controls };
    Flight { controls, rests: Rests { pitch: true, roll: true }, ..*flight }
}

/// The twist grip closed, or open again: to where it was set for the
/// governor to take over.
pub fn turned(open: bool) -> Option<f64> {
    Some(if open { 0.0 } else { CLOSED })
}

/// The keys of the flaps, which a helicopter has not: they open and close
/// its twist grip, by steps with the governor off.
pub fn rolled(flight: &Flight, open: bool) -> Flight {
    let c = &flight.controls;
    let now = c.grip.unwrap_or(flight.state.rotors.grip);
    let grip = if c.governor_off && now > CLOSED + 0.5 { Some(now + if open { STEP } else { -STEP }) } else { turned(open) };
    Flight { controls: Controls { grip, ..*c }, ..*flight }
}

/// `flight` with the level flight found for it: the cyclic and the pedals
/// rest where they hold it, and the collective is there.
pub fn settled(flight: Flight, found: Option<(State, Controls)>) -> Flight {
    let Some((state, c)) = found else { return flight };
    let controls = Controls { trim: c.pitch, roll_trim: c.roll, yaw_trim: c.yaw, throttle: c.throttle, ..flight.controls };
    Flight { state, controls, ..flight }
}
