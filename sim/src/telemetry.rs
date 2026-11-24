//! Values a pilot reads off the instruments, derived from the state.

use glam::EulerRot;
use serde::{Deserialize, Serialize};

use crate::aero::{SEA_LEVEL_DENSITY, air_data};
use crate::aircraft::Aircraft;
use crate::earth::Earth;
use geodesy::local;
use crate::ground::ground_loads;
use crate::state::{Controls, State};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Telemetry {
    /// Latitude and longitude, rad.
    pub lat: f64,
    pub lon: f64,
    /// Indicated airspeed, m/s.
    pub ias: f64,
    /// True airspeed, m/s.
    pub tas: f64,
    /// Altitude above sea level, m.
    pub altitude: f64,
    /// Height above the ground directly below, m.
    pub height: f64,
    /// Climb rate, m/s.
    pub vertical_speed: f64,
    /// True heading, pitch and roll, rad. Heading is 0..2pi from north.
    pub heading: f64,
    pub pitch: f64,
    pub roll: f64,
    /// Angle of attack, rad.
    pub alpha: f64,
    pub stalled: bool,
    pub on_ground: bool,
}

pub fn telemetry(ac: &Aircraft, earth: &Earth, s: &State) -> Telemetry {
    let local = local(s.pos);
    let g = local.geodetic;
    let altitude = g.height - (earth.sea_level)(g.lat, g.lon);
    let air = air_data(s, altitude, earth.temperature_offset);
    let to_ned = local.frame.conjugate();
    let (yaw, pitch, roll) = (to_ned * s.att).to_euler(EulerRot::ZYX);
    Telemetry {
        lat: g.lat,
        lon: g.lon,
        ias: air.tas * (air.density / SEA_LEVEL_DENSITY).sqrt(),
        tas: air.tas,
        altitude,
        height: g.height - (earth.ground)(g.lat, g.lon),
        vertical_speed: -(to_ned * s.vel).z,
        heading: yaw.rem_euclid(std::f64::consts::TAU),
        pitch,
        roll,
        alpha: air.alpha,
        stalled: air.tas > 5.0 && air.alpha.abs() > ac.lift.stall_alpha,
        on_ground: ground_loads(ac, earth, s, &local, &Controls::default()).on_ground,
    }
}
