//! Aircraft description. Plain data, loaded from a TOML file so it can be
//! tuned without recompiling.

use glam::DVec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Aircraft {
    pub name: String,
    pub mass: f64,
    pub inertia: DVec3,
    pub wing_area: f64,
    pub wing_span: f64,
    pub chord: f64,
    pub engine: Engine,
    pub deflection: Deflection,
    pub lift: Lift,
    pub drag: Drag,
    pub side: Side,
    pub roll: Roll,
    pub pitch: Pitch,
    pub yaw: Yaw,
    pub contacts: Vec<Contact>,
    pub hull: Hull,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Engine {
    pub power: f64,
    pub prop_efficiency: f64,
    pub static_thrust: f64,
    /// Crankshaft speed with the throttle closed and wide open, rev/min.
    pub idle_rpm: f64,
    pub max_rpm: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Deflection {
    pub elevator: f64,
    pub aileron: f64,
    pub rudder: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Lift {
    pub cl0: f64,
    pub cl_alpha: f64,
    pub cl_elevator: f64,
    pub stall_alpha: f64,
    pub stall_sharpness: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Drag {
    pub cd0: f64,
    pub induced: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Side {
    pub cy_beta: f64,
    pub cy_rudder: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Roll {
    pub cl_beta: f64,
    pub cl_p: f64,
    pub cl_r: f64,
    pub cl_aileron: f64,
    pub cl_rudder: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pitch {
    pub cm0: f64,
    pub cm_alpha: f64,
    pub cm_q: f64,
    pub cm_elevator: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Yaw {
    pub cn_beta: f64,
    pub cn_p: f64,
    pub cn_r: f64,
    pub cn_aileron: f64,
    pub cn_rudder: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Contact {
    pub name: String,
    pub pos: DVec3,
    pub stiffness: f64,
    pub damping: f64,
    pub mu_roll: f64,
    pub mu_side: f64,
    pub mu_brake: f64,
    pub steer_max: f64,
    pub max_compression: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hull {
    pub points: Vec<DVec3>,
}

impl Aircraft {
    pub fn from_toml(text: &str) -> Result<Aircraft, toml::de::Error> {
        toml::from_str(text)
    }
}
