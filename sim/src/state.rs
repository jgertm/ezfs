//! Simulation state and pilot controls. Both are plain serializable data:
//! a snapshot of `State` is everything needed to resume a flight.
//!
//! The world frame is ECEF (see `geodesy`). The body frame is FRD
//! (forward, right, down).

use glam::{DQuat, DVec3, EulerRot};
use serde::{Deserialize, Serialize};

use crate::aircraft::Aircraft;
use crate::earth::Earth;
use geodesy::{Geodetic, ned_frame, to_ecef};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// Seconds since the start of the flight.
    pub time: f64,
    /// Position of the centre of gravity, ECEF, m.
    pub pos: DVec3,
    /// Velocity relative to the earth, ECEF, m/s.
    pub vel: DVec3,
    /// Attitude: rotates body vectors into ECEF.
    pub att: DQuat,
    /// Angular velocity (roll, pitch, yaw rates), body frame, rad/s.
    pub omega: DVec3,
    pub crashed: bool,
}

/// Pilot inputs, already shaped. Stick axes are -1..1, the rest 0..1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Controls {
    /// Positive pulls the stick back (nose up).
    pub pitch: f64,
    /// Positive rolls right.
    pub roll: f64,
    /// Positive is right pedal (nose right).
    pub yaw: f64,
    pub throttle: f64,
    pub brake: f64,
    /// Pitch trim, added to the pitch stick.
    pub trim: f64,
}

impl State {
    /// Level, at a position and true heading, moving forward at `speed`.
    /// The position's height is above the ellipsoid.
    pub fn at(position: Geodetic, heading: f64, speed: f64) -> State {
        let att = ned_frame(position.lat, position.lon)
            * DQuat::from_euler(EulerRot::ZYX, heading, 0.0, 0.0);
        State {
            time: 0.0,
            pos: to_ecef(position),
            vel: att * DVec3::new(speed, 0.0, 0.0),
            att,
            omega: DVec3::ZERO,
            crashed: false,
        }
    }

    /// Standing still on the ground, wheels just touching.
    pub fn parked(ac: &Aircraft, earth: &Earth, lat: f64, lon: f64, heading: f64) -> State {
        let lowest = ac.contacts.iter().map(|c| c.pos.z).fold(0.0, f64::max);
        let height = (earth.ground)(lat, lon) + lowest;
        State::at(Geodetic { lat, lon, height }, heading, 0.0)
    }
}
