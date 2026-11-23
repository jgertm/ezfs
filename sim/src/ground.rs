//! Ground contact: spring-damper landing gear with tyre friction, on a
//! flat world at down = 0.

use glam::DVec3;

use crate::aircraft::{Aircraft, Contact};
use crate::state::{Controls, State};

/// Slip speeds (m/s) over which friction builds to its full value. Keeps
/// friction well behaved at rest instead of chattering around zero.
const ROLL_SLIP: f64 = 0.05;
const SIDE_SLIP: f64 = 0.3;

#[derive(Clone, Copy, Debug, Default)]
pub struct GroundLoads {
    /// World frame, N.
    pub force: DVec3,
    /// About the centre of gravity, body frame, N m.
    pub moment: DVec3,
    pub on_ground: bool,
    pub crashed: bool,
}

/// How far a body-frame point is below the ground, m.
fn depth(s: &State, point: DVec3) -> f64 {
    (s.pos + s.att * point).z
}

fn contact_force(s: &State, c: &Controls, contact: &Contact) -> Option<(DVec3, DVec3)> {
    let arm = s.att * contact.pos;
    let depth = (s.pos + arm).z;
    if depth <= 0.0 {
        return None;
    }
    let vel = s.vel + s.att * s.omega.cross(contact.pos);
    let normal = (contact.stiffness * depth + contact.damping * vel.z).max(0.0);

    // Wheel heading on the ground plane, steered for the nose wheel.
    let (sin_s, cos_s) = (c.yaw.clamp(-1.0, 1.0) * contact.steer_max).sin_cos();
    let heading = s.att * DVec3::new(cos_s, sin_s, 0.0);
    let forward = DVec3::new(heading.x, heading.y, 0.0).normalize_or_zero();
    let right = DVec3::Z.cross(forward);

    let mu_long = contact.mu_roll + contact.mu_brake * c.brake.clamp(0.0, 1.0);
    let long = -mu_long * normal * (vel.dot(forward) / ROLL_SLIP).clamp(-1.0, 1.0);
    let side = -contact.mu_side * normal * (vel.dot(right) / SIDE_SLIP).clamp(-1.0, 1.0);

    Some((arm, forward * long + right * side - DVec3::Z * normal))
}

pub fn ground_loads(ac: &Aircraft, s: &State, c: &Controls) -> GroundLoads {
    let hull_hit = ac.hull.points.iter().any(|&p| depth(s, p) > 0.0);
    let collapsed = ac
        .contacts
        .iter()
        .any(|k| depth(s, k.pos) > k.max_compression);

    ac.contacts
        .iter()
        .filter_map(|k| contact_force(s, c, k))
        .fold(
            GroundLoads {
                crashed: hull_hit || collapsed,
                ..GroundLoads::default()
            },
            |acc, (arm, force)| GroundLoads {
                force: acc.force + force,
                moment: acc.moment + s.att.conjugate() * arm.cross(force),
                on_ground: true,
                ..acc
            },
        )
}
