//! Ground contact: spring-damper landing gear with tyre friction. Worked
//! out in the local NED frame at the aircraft, with the ground under each
//! contact point treated as level.

use glam::{DQuat, DVec3};

use crate::aircraft::{Aircraft, Contact};
use crate::earth::{Earth, Surface};
use geodesy::Local;
use crate::state::{Controls, State};

/// Slip speeds (m/s) over which friction builds to its full value. Keeps
/// friction well behaved at rest instead of chattering around zero.
const ROLL_SLIP: f64 = 0.05;
const SIDE_SLIP: f64 = 0.3;

#[derive(Clone, Copy, Debug, Default)]
pub struct GroundLoads {
    /// ECEF, N.
    pub force: DVec3,
    /// About the centre of gravity, body frame, N m.
    pub moment: DVec3,
    pub on_ground: bool,
    pub crashed: bool,
}

/// The aircraft's motion as seen from the ground beneath it.
struct Motion<'a> {
    local: &'a Local,
    ground: Surface<'a>,
    /// Body to local NED.
    att: DQuat,
    /// Local NED, m/s.
    vel: DVec3,
    omega: DVec3,
}

impl Motion<'_> {
    /// How far a body-frame point is below the ground, m.
    fn depth(&self, point: DVec3) -> f64 {
        let at = self.local.offset(self.att * point);
        (self.ground)(at.lat, at.lon) - at.height
    }
}

/// Lever arm and force of one contact, local NED, if it touches.
fn contact_force(m: &Motion, c: &Controls, contact: &Contact) -> Option<(DVec3, DVec3)> {
    let depth = m.depth(contact.pos);
    if depth <= 0.0 {
        return None;
    }
    let arm = m.att * contact.pos;
    let vel = m.vel + m.att * m.omega.cross(contact.pos);
    let normal = (contact.stiffness * depth + contact.damping * vel.z).max(0.0);

    // Wheel heading on the ground plane, steered for the nose wheel.
    let (sin_s, cos_s) = (c.yaw.clamp(-1.0, 1.0) * contact.steer_max).sin_cos();
    let heading = m.att * DVec3::new(cos_s, sin_s, 0.0);
    let forward = DVec3::new(heading.x, heading.y, 0.0).normalize_or_zero();
    let right = DVec3::Z.cross(forward);

    let mu_long = contact.mu_roll + contact.mu_brake * c.brake.clamp(0.0, 1.0);
    let long = -mu_long * normal * (vel.dot(forward) / ROLL_SLIP).clamp(-1.0, 1.0);
    let side = -contact.mu_side * normal * (vel.dot(right) / SIDE_SLIP).clamp(-1.0, 1.0);

    Some((arm, forward * long + right * side - DVec3::Z * normal))
}

pub fn ground_loads(
    ac: &Aircraft,
    earth: &Earth,
    s: &State,
    local: &Local,
    c: &Controls,
) -> GroundLoads {
    let to_ned = local.frame.conjugate();
    let m = Motion {
        local,
        ground: earth.ground,
        att: to_ned * s.att,
        vel: to_ned * s.vel,
        omega: s.omega,
    };
    let hull_hit = ac.hull.points.iter().any(|&p| m.depth(p) > 0.0);
    let collapsed = ac
        .contacts
        .iter()
        .any(|k| m.depth(k.pos) > k.max_compression);

    ac.contacts
        .iter()
        .filter_map(|k| contact_force(&m, c, k))
        .fold(
            GroundLoads {
                crashed: hull_hit || collapsed,
                ..GroundLoads::default()
            },
            |acc, (arm, force)| GroundLoads {
                force: acc.force + local.frame * force,
                moment: acc.moment + m.att.conjugate() * arm.cross(force),
                on_ground: true,
                ..acc
            },
        )
}
