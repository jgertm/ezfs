//! Rigid body equations of motion, integrated in ECEF, which turns with
//! the earth.
//!
//! Position and velocity are relative to the earth. In those axes
//! Newton's law gains two terms: the centrifugal acceleration, which is
//! part of gravity as `geodesy::gravity` gives it, and the Coriolis
//! acceleration, -2 W x v, with W the earth's angular velocity.
//!
//! `State::omega` is the body's angular velocity relative to the earth,
//! which is what the attitude integrates. Euler's equation holds for the
//! angular velocity relative to inertial space, w_i = w + W (in body
//! axes), so
//!
//!     I dw_i/dt = M - w_i x (I w_i),    dw/dt = dw_i/dt + w x W
//!
//! the last term because W, fixed in the earth, turns as seen from the
//! body. A parked aircraft therefore turns with the earth with no moment
//! on it.

use glam::{DQuat, DVec3};

use crate::aero::{aero_loads, air_data};
use crate::aircraft::Aircraft;
use crate::earth::Earth;
use geodesy::gravity::{ROTATION, normal_gravity};
use geodesy::local;
use crate::ground::ground_loads;
use crate::state::{Controls, State};

/// Fixed simulation timestep, s. The gear springs need a small step.
pub const DT: f64 = 1.0 / 250.0;

/// Advances the simulation by `dt` seconds. A crashed aircraft stays put.
pub fn step(ac: &Aircraft, earth: &Earth, s: &State, c: &Controls, dt: f64) -> State {
    if s.crashed {
        return *s;
    }
    let local = local(s.pos);
    let g = local.geodetic;
    let air = air_data(s, g.height - (earth.sea_level)(g.lat, g.lon), earth.temperature_offset);
    let aero = aero_loads(ac, &air, s.omega, c);
    let ground = ground_loads(ac, earth, s, &local, c);
    if ground.crashed {
        return State { crashed: true, ..*s };
    }

    let force = s.att * aero.force + ground.force;
    let moment = aero.moment + ground.moment;
    let gravity = normal_gravity(s.pos);
    let coriolis = -2.0 * ROTATION.cross(s.vel);

    // Semi-implicit Euler: new velocities first, then positions from them.
    let vel = s.vel + (force / ac.mass + gravity + coriolis) * dt;
    let i = ac.inertia;
    let earth_rate = s.att.conjugate() * ROTATION;
    let w = s.omega + earth_rate;
    let omega = s.omega
        + (DVec3::new(
            (moment.x - (i.z - i.y) * w.y * w.z) / i.x,
            (moment.y - (i.x - i.z) * w.z * w.x) / i.y,
            (moment.z - (i.y - i.x) * w.x * w.y) / i.z,
        ) + s.omega.cross(earth_rate))
            * dt;
    let spin = s.att * DQuat::from_xyzw(omega.x, omega.y, omega.z, 0.0);

    State {
        time: s.time + dt,
        pos: s.pos + vel * dt,
        vel,
        att: (s.att + spin * (0.5 * dt)).normalize(),
        omega,
        crashed: false,
    }
}
