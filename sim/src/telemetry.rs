//! Values a pilot reads off the instruments, derived from the state.

use glam::EulerRot;
use serde::{Deserialize, Serialize};

use crate::aero::{air_at, equivalent_airspeed};
use crate::aircraft::Aircraft;
use crate::earth::Earth;
use crate::ground::ground_loads;
use crate::state::{Controls, State};
use geodesy::local;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Telemetry {
    /// Latitude and longitude, rad.
    pub lat: f64,
    pub lon: f64,
    /// Indicated airspeed, m/s: equivalent airspeed, what an instrument
    /// without errors shows. A handbook's "calibrated" airspeed.
    pub ias: f64,
    /// True airspeed, m/s.
    pub tas: f64,
    pub mach: f64,
    /// Altitude above sea level, m.
    pub altitude: f64,
    /// Height above the ground directly below, m.
    pub height: f64,
    /// Climb rate, m/s.
    pub vertical_speed: f64,
    /// Speed over the ground, along it, m/s.
    pub ground_speed: f64,
    /// True heading, pitch and roll, rad. Heading is 0..2pi from north.
    pub heading: f64,
    pub pitch: f64,
    pub roll: f64,
    /// Angle of attack and sideslip, rad.
    pub alpha: f64,
    pub beta: f64,
    /// Engine speed, rev/min.
    pub rpm: f64,
    #[serde(default)]
    pub jet_spool: Option<f64>,
    /// Where the flaps are, 0 to 1, and that as an angle, rad: the flap
    /// surfaces' largest travel times it.
    pub flap: f64,
    #[serde(default)]
    pub flap_angle: f64,
    /// Retractable gear, 0 down and locked to 1 up; None for fixed gear.
    #[serde(default)]
    pub gear: Option<f64>,
    /// An airbrake, 0 in to 1 out; None for none.
    #[serde(default)]
    pub airbrake: Option<f64>,
    /// Fraction of the wing's flow that is attached, by area.
    pub attached: f64,
    pub stalled: bool,
    pub on_ground: bool,
    /// Whether the aircraft has aileron and rudder trim in the cockpit.
    #[serde(default)]
    pub aileron_trim: bool,
    #[serde(default)]
    pub rudder_trim: bool,
}

/// Below this attached fraction the wing counts as stalled.
const STALLED: f64 = 0.6;

pub fn telemetry(ac: &Aircraft, earth: &Earth, s: &State) -> Telemetry {
    let local = local(s.pos);
    let g = local.geodetic;
    let altitude = earth.altitude(g.lat, g.lon, g.height);
    let air = air_at(earth, s, &local);
    let to_ned = local.frame.conjugate();
    let (yaw, pitch, roll) = (to_ned * s.att).to_euler(EulerRot::ZYX);
    let (area, attached) = ac
        .strips
        .iter()
        .zip(&s.attached)
        .filter(|(strip, _)| strip.main)
        .fold((0.0, 0.0), |(area, sum), (strip, f)| (area + strip.area, sum + strip.area * f));
    let attached = if area > 0.0 { attached / area } else { 1.0 };
    let jet_spool = match ac.engine {
        crate::propulsion::Engine::Turbojet(j) => Some(j.spool(s.core)),
        _ => None,
    };
    Telemetry {
        lat: g.lat,
        lon: g.lon,
        ias: equivalent_airspeed(&air),
        tas: air.tas,
        mach: air.mach,
        altitude,
        height: g.height - (earth.ground)(g.lat, g.lon),
        vertical_speed: -(to_ned * s.vel).z,
        ground_speed: (to_ned * s.vel).truncate().length(),
        heading: yaw.rem_euclid(std::f64::consts::TAU),
        pitch,
        roll,
        alpha: air.alpha,
        beta: air.beta,
        jet_spool,
        rpm: match ac.engine {
            crate::propulsion::Engine::Turbojet(j) => j.compressor_rpm * j.spool(s.core),
            _ => s.engine_speed * 60.0 / std::f64::consts::TAU,
        },
        flap: s.flap,
        flap_angle: s.flap
            * ac.strips
                .iter()
                .flat_map(|strip| strip.controls.iter().flatten())
                .filter(|c| c.input == crate::aircraft::Input::Flap)
                .map(|c| c.max.abs().max(c.min.abs()))
                .fold(0.0, f64::max),
        gear: ac.gear_time.map(|_| s.gear),
        airbrake: ac.airbrake_time.map(|_| s.airbrake),
        attached,
        stalled: air.tas > 5.0 && attached < STALLED,
        on_ground: ground_loads(ac, earth, s, &local, &Controls::default()).on_ground,
        aileron_trim: ac.lateral_trim.aileron.is_some_and(|k| k.cockpit.is_some()),
        rudder_trim: ac.lateral_trim.rudder.is_some_and(|k| k.cockpit.is_some()),
    }
}

/// What the engine and propeller are doing.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Powerplant {
    /// Power at the shaft, W.
    pub power: f64,
    /// The same as a fraction of rated power.
    pub power_fraction: f64,
    /// Fuel burnt, kg/s.
    pub fuel_flow: f64,
    /// Force along the propeller's shaft, N.
    pub thrust: f64,
}

pub fn powerplant(ac: &Aircraft, earth: &Earth, s: &State, c: &Controls) -> Powerplant {
    let air = air_at(earth, s, &local(s.pos));
    let flow = -(air.v_body + s.omega.cross(ac.rotor.hub));
    let ram = ac.rotor.ram(&air.air, flow, s.induced);
    let drive = crate::aero::drive(&air, s, c, ram);
    let power = ac.engine.torque(&drive) * s.engine_speed;
    Powerplant {
        power,
        power_fraction: match ac.engine {
            crate::propulsion::Engine::Turbojet(j) => j.thrust(&drive) / j.wet_thrust,
            _ => power / ac.engine.rated_power(),
        },
        fuel_flow: ac.engine.fuel_flow(&drive),
        thrust: ac.rotor.loads(&air.air, flow, s.engine_speed, s.induced, s.blade_pitch).thrust + ac.engine.jet_thrust(&drive),
    }
}

/// What the aircraft's sound is made from: the propeller's speed and
/// loads, the gas generator, and the air it flies through.
#[derive(Clone, Copy, Debug)]
pub struct Heard {
    /// The propeller's speed, rad/s.
    pub shaft_speed: f64,
    /// The propeller's own thrust along its shaft, N, and the torque the
    /// air puts on it, N m: what it does to the air.
    pub thrust: f64,
    pub torque: f64,
    /// A turboprop's gas generator power over its rated power; 0 for a
    /// piston engine.
    pub core: f64,
    /// The aircraft's velocity through the air, body axes, m/s.
    pub velocity: glam::DVec3,
    /// The air's velocity at the propeller's hub relative to it, body
    /// axes, m/s: the aircraft's motion and rotation, and the velocity
    /// every strip's horseshoe vortex induces there (the wing's upwash),
    /// as `aero` works out the flow at a strip.
    pub inflow: glam::DVec3,
    /// The velocity the propeller induces through its disc, m/s.
    pub induced: f64,
    pub air: crate::atmosphere::Air,
}

pub fn heard(ac: &Aircraft, earth: &Earth, s: &State, controls: &Controls) -> Heard {
    let air = air_at(earth, s, &local(s.pos));
    let flow = -(air.v_body + s.omega.cross(ac.rotor.hub));
    let loads = ac.rotor.loads(&air.air, flow, s.engine_speed, s.induced, s.blade_pitch);
    let upwash: glam::DVec3 = ac
        .strips
        .iter()
        .zip(&s.circulation)
        .map(|(strip, circulation)| crate::vortex::induced(&strip.horseshoe, ac.rotor.hub, false) * *circulation)
        .sum();
    let core = match &ac.engine {
        crate::propulsion::Engine::Turboprop(t) => s.core / t.rated_power,
        crate::propulsion::Engine::Turbojet(_) => s.core,
        crate::propulsion::Engine::Piston(_) => 0.0,
    };
    Heard {
        shaft_speed: s.propeller_speed(),
        thrust: match ac.engine {
            crate::propulsion::Engine::Turbojet(j) => j.thrust(&crate::aero::drive(&air, s, controls, 0.0)),
            _ => loads.thrust,
        },
        torque: loads.torque,
        core,
        velocity: air.v_body,
        inflow: flow + upwash,
        induced: s.induced,
        air: air.air,
    }
}
