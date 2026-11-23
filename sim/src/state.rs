//! Simulation state and pilot controls. Both are plain serializable data:
//! a snapshot of `State` is everything needed to resume a flight.
//!
//! World frame is NED (north, east, down) with the ground at down = 0.
//! Body frame is FRD (forward, right, down).

use glam::{DQuat, DVec3, EulerRot};
use serde::{Deserialize, Serialize};

use crate::aircraft::Aircraft;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// Seconds since the start of the flight.
    pub time: f64,
    /// Position of the centre of gravity, world frame, m.
    pub pos: DVec3,
    /// Velocity, world frame, m/s.
    pub vel: DVec3,
    /// Attitude: rotates body vectors into the world frame.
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
    /// Standing still on the ground, wheels just touching.
    pub fn parked(ac: &Aircraft, north: f64, east: f64, heading: f64) -> State {
        let lowest = ac.contacts.iter().map(|c| c.pos.z).fold(0.0, f64::max);
        State {
            time: 0.0,
            pos: DVec3::new(north, east, -lowest),
            vel: DVec3::ZERO,
            att: DQuat::from_euler(EulerRot::ZYX, heading, 0.0, 0.0),
            omega: DVec3::ZERO,
            crashed: false,
        }
    }

    /// Level flight at the given altitude (m), true airspeed (m/s) and heading.
    pub fn airborne(altitude: f64, speed: f64, heading: f64) -> State {
        let att = DQuat::from_euler(EulerRot::ZYX, heading, 0.0, 0.0);
        State {
            time: 0.0,
            pos: DVec3::new(0.0, 0.0, -altitude),
            vel: att * DVec3::new(speed, 0.0, 0.0),
            att,
            omega: DVec3::ZERO,
            crashed: false,
        }
    }
}
