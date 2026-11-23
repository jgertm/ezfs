//! Values a pilot reads off the instruments, derived from the state.

use glam::EulerRot;
use serde::{Deserialize, Serialize};

use crate::aero::{SEA_LEVEL_DENSITY, air_data};
use crate::aircraft::Aircraft;
use crate::ground::ground_loads;
use crate::state::{Controls, State};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Telemetry {
    /// Indicated airspeed, m/s.
    pub ias: f64,
    /// True airspeed, m/s.
    pub tas: f64,
    /// Altitude above the ground, m.
    pub altitude: f64,
    /// Climb rate, m/s.
    pub vertical_speed: f64,
    /// Heading, pitch and roll, rad. Heading is 0..2pi from north.
    pub heading: f64,
    pub pitch: f64,
    pub roll: f64,
    /// Angle of attack, rad.
    pub alpha: f64,
    pub stalled: bool,
    pub on_ground: bool,
}

pub fn telemetry(ac: &Aircraft, s: &State) -> Telemetry {
    let air = air_data(s);
    let (yaw, pitch, roll) = s.att.to_euler(EulerRot::ZYX);
    Telemetry {
        ias: air.tas * (air.density / SEA_LEVEL_DENSITY).sqrt(),
        tas: air.tas,
        altitude: -s.pos.z,
        vertical_speed: -s.vel.z,
        heading: yaw.rem_euclid(std::f64::consts::TAU),
        pitch,
        roll,
        alpha: air.alpha,
        stalled: air.tas > 5.0 && air.alpha.abs() > ac.lift.stall_alpha,
        on_ground: ground_loads(ac, s, &Controls::default()).on_ground,
    }
}
