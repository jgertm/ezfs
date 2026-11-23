//! Rigid body equations of motion, integrated in ECEF. The earth's
//! rotation is ignored: the earth-fixed frame is treated as inertial.

use glam::{DQuat, DVec3};

use crate::aero::{aero_loads, air_data};
use crate::aircraft::Aircraft;
use crate::geodesy::{Terrain, local};
use crate::ground::ground_loads;
use crate::state::{Controls, State};

pub const GRAVITY: f64 = 9.80665;

/// Fixed simulation timestep, s. The gear springs need a small step.
pub const DT: f64 = 1.0 / 250.0;

/// Advances the simulation by `dt` seconds. A crashed aircraft stays put.
pub fn step(ac: &Aircraft, terrain: Terrain, s: &State, c: &Controls, dt: f64) -> State {
    if s.crashed {
        return *s;
    }
    let local = local(s.pos);
    let air = air_data(s, local.geodetic.height);
    let aero = aero_loads(ac, &air, s.omega, c);
    let ground = ground_loads(ac, terrain, s, &local, c);
    if ground.crashed {
        return State { crashed: true, ..*s };
    }

    let force = s.att * aero.force + ground.force;
    let moment = aero.moment + ground.moment;
    let gravity = local.frame * DVec3::Z * GRAVITY;

    // Semi-implicit Euler: new velocities first, then positions from them.
    let vel = s.vel + (force / ac.mass + gravity) * dt;
    let i = ac.inertia;
    let w = s.omega;
    let omega = w
        + DVec3::new(
            (moment.x - (i.z - i.y) * w.y * w.z) / i.x,
            (moment.y - (i.x - i.z) * w.z * w.x) / i.y,
            (moment.z - (i.y - i.x) * w.x * w.y) / i.z,
        ) * dt;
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
