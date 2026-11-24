//! Aerodynamic and propulsive loads from a stability-derivative model.

use glam::DVec3;

use crate::aircraft::Aircraft;
use crate::state::{Controls, State};

pub const SEA_LEVEL_DENSITY: f64 = 1.225;

/// ISA troposphere air density, kg/m^3, for an altitude in metres.
pub fn density(altitude: f64) -> f64 {
    SEA_LEVEL_DENSITY * (1.0 - 2.25577e-5 * altitude).max(0.0).powf(4.2559)
}

/// The air as the aircraft sees it.
#[derive(Clone, Copy, Debug)]
pub struct AirData {
    /// Velocity relative to the air, body frame, m/s.
    pub v_body: DVec3,
    /// True airspeed, m/s.
    pub tas: f64,
    /// Angle of attack, rad.
    pub alpha: f64,
    /// Sideslip angle, rad.
    pub beta: f64,
    pub density: f64,
    /// Dynamic pressure, Pa.
    pub qbar: f64,
}

/// `altitude` is the aircraft's height above sea level, m.
pub fn air_data(s: &State, altitude: f64) -> AirData {
    let v_body = s.att.conjugate() * s.vel;
    let tas = v_body.length();
    let density = density(altitude);
    let (alpha, beta) = if tas > 0.1 {
        (
            v_body.z.atan2(v_body.x),
            (v_body.y / tas).clamp(-1.0, 1.0).asin(),
        )
    } else {
        (0.0, 0.0)
    };
    AirData {
        v_body,
        tas,
        alpha,
        beta,
        density,
        qbar: 0.5 * density * tas * tas,
    }
}

/// Force and moment about the centre of gravity, body frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Loads {
    pub force: DVec3,
    pub moment: DVec3,
}

/// 0 in attached flow, 1 when fully stalled, with a smooth transition
/// around the stall angle.
fn stall_blend(alpha: f64, stall_alpha: f64, sharpness: f64) -> f64 {
    let a = (-sharpness * (alpha - stall_alpha)).exp();
    let b = (sharpness * (alpha + stall_alpha)).exp();
    (1.0 + a + b) / ((1.0 + a) * (1.0 + b))
}

/// Propeller thrust along the body x axis, N. Constant power, capped by
/// static thrust at low speed, falling off with air density.
pub fn thrust(ac: &Aircraft, air: &AirData, throttle: f64) -> f64 {
    let e = &ac.engine;
    let available = e.prop_efficiency * e.power * air.density / SEA_LEVEL_DENSITY;
    let v_min = e.prop_efficiency * e.power / e.static_thrust;
    throttle.clamp(0.0, 1.0) * available / air.v_body.x.max(v_min)
}

/// Engine speed, rev/min. It follows the throttle alone: there is no
/// engine model yet, and a fixed-pitch propeller really turns faster as
/// the airspeed rises.
pub fn engine_rpm(ac: &Aircraft, throttle: f64) -> f64 {
    let e = &ac.engine;
    e.idle_rpm + throttle.clamp(0.0, 1.0) * (e.max_rpm - e.idle_rpm)
}

pub fn aero_loads(ac: &Aircraft, air: &AirData, omega: DVec3, c: &Controls) -> Loads {
    let thrust = DVec3::new(thrust(ac, air, c.throttle), 0.0, 0.0);
    if air.tas < 0.1 {
        return Loads {
            force: thrust,
            moment: DVec3::ZERO,
        };
    }

    // Surface deflections in the usual sign convention: positive elevator
    // is trailing edge down, positive aileron rolls right, positive rudder
    // yaws left.
    let elevator = -(c.pitch + c.trim).clamp(-1.0, 1.0) * ac.deflection.elevator;
    let aileron = c.roll.clamp(-1.0, 1.0) * ac.deflection.aileron;
    let rudder = -c.yaw.clamp(-1.0, 1.0) * ac.deflection.rudder;

    let (sin_a, cos_a) = air.alpha.sin_cos();
    let stalled = stall_blend(air.alpha, ac.lift.stall_alpha, ac.lift.stall_sharpness);
    let attached = 1.0 - stalled;

    // Past the stall the wing behaves like a flat plate.
    let cl_linear = ac.lift.cl0 + ac.lift.cl_alpha * air.alpha;
    let cl_plate = 2.0 * sin_a * cos_a;
    let cl = attached * cl_linear + stalled * cl_plate + ac.lift.cl_elevator * elevator;
    let cd = ac.drag.cd0
        + attached * ac.drag.induced * cl_linear * cl_linear
        + stalled * 2.0 * sin_a * sin_a;
    let cy = ac.side.cy_beta * air.beta + ac.side.cy_rudder * rudder;

    // Non-dimensional body rates.
    let p = omega.x * ac.wing_span / (2.0 * air.tas);
    let q = omega.y * ac.chord / (2.0 * air.tas);
    let r = omega.z * ac.wing_span / (2.0 * air.tas);

    let c_roll = ac.roll.cl_beta * air.beta
        + ac.roll.cl_p * p
        + ac.roll.cl_r * r
        + ac.roll.cl_aileron * aileron
        + ac.roll.cl_rudder * rudder;
    // sin(alpha) rather than alpha keeps the moment continuous when the
    // aircraft is tumbling or sliding backwards.
    let c_pitch = ac.pitch.cm0
        + ac.pitch.cm_alpha * sin_a
        + ac.pitch.cm_q * q
        + ac.pitch.cm_elevator * elevator;
    let c_yaw = ac.yaw.cn_beta * air.beta
        + ac.yaw.cn_p * p
        + ac.yaw.cn_r * r
        + ac.yaw.cn_aileron * aileron
        + ac.yaw.cn_rudder * rudder;

    let qs = air.qbar * ac.wing_area;
    Loads {
        force: thrust
            + qs * DVec3::new(
                cl * sin_a - cd * cos_a,
                cy,
                -cl * cos_a - cd * sin_a,
            ),
        moment: qs
            * DVec3::new(
                ac.wing_span * c_roll,
                ac.chord * c_pitch,
                ac.wing_span * c_yaw,
            ),
    }
}
