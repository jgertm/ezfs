//! Ground contact: spring-damper landing gear with tyre friction. Worked
//! out in the local NED frame at the aircraft. The ground under each
//! contact point is a plane with the terrain's slope there.
//!
//! **Tyres.** A tyre grips through its own elasticity: the tread in
//! contact with the ground stays put while the wheel moves, the carcass
//! deflects, and the deflection is the force. Each contact carries that
//! deflection as two numbers of state, along and across the wheel, in
//! metres at the ground. Across the wheel,
//!
//!     dz/dt = v_side - (|v_roll| / L + |v_side| / z_max) z,    F = -k z
//!
//! - standing still, z follows the wheel's sideways movement and the
//!   tyre is a spring: a parked aircraft does not creep;
//! - rolling, tread that has deflected leaves the contact patch and
//!   fresh tread arrives, over the relaxation length L, so z settles at
//!   L tan(slip angle): the side force grows with the slip angle, which
//!   is how a tyre corners;
//! - sliding, z stops at z_max, where the force is all the friction
//!   there is.
//!
//! This is the stretched-string tyre of von Schlippe, as in Smiley and
//! Horne, "Mechanical properties of pneumatic tires with special
//! reference to modern aircraft tires", NASA TR R-64 (1960). Their
//! cornering force levels off at a slip angle between 5 and 10 degrees;
//! 7 is used, with a relaxation length of a quarter of a metre, about
//! the footprint of a light aircraft's tyre. Those two and the friction
//! coefficient fix k: full friction at z_max = L tan(7 deg).
//!
//! Along the wheel the same, without the rolling term: a free wheel
//! turns, so only rolling resistance and the brakes hold it, and they
//! hold a standing aircraft like a spring until the force passes what
//! they can give.

use glam::{DQuat, DVec2, DVec3};

use crate::aircraft::{Aircraft, Contact};
use crate::earth::{Earth, Surface};
use crate::state::{Controls, State};
use geodesy::Local;

/// The most contact points an aircraft may have: the state holds a tyre
/// deflection for each.
pub const MAX_CONTACTS: usize = 8;

/// Slip angle at which a rolling tyre gives all its side force, rad, and
/// the distance it rolls to take up a new deflection, m.
const FULL_SLIP_ANGLE: f64 = 0.12;
const RELAXATION_LENGTH: f64 = 0.25;
/// Damping of the tyre's elasticity, as a fraction of critical for the
/// load it carries. Rubber is lossy.
const TYRE_DAMPING: f64 = 0.4;

#[derive(Clone, Copy, Debug, Default)]
pub struct GroundLoads {
    /// ECEF, N.
    pub force: DVec3,
    /// About the centre of gravity, body frame, N m.
    pub moment: DVec3,
    pub on_ground: bool,
    pub crashed: bool,
    /// For each contact, how fast its tyre's deflection (along, across)
    /// is being fed, m/s, and the rate at which it relaxes, 1/s.
    pub tyre_feed: [DVec2; MAX_CONTACTS],
    pub tyre_decay: [DVec2; MAX_CONTACTS],
    /// Which contacts touch the ground. Not to be told from the feed
    /// and the decay, which a wheel standing still has none of.
    pub touching: [bool; MAX_CONTACTS],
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

/// Distance either side of a point over which the ground's slope is
/// measured, m.
const SLOPE_BASE: f64 = 0.5;

impl Motion<'_> {
    /// How far a body-frame point is below the ground, m, measured
    /// straight down.
    fn depth(&self, point: DVec3) -> f64 {
        let at = self.local.offset(self.att * point);
        (self.ground)(at.lat, at.lon) - at.height
    }

    /// The unit vector out of the ground under a body-frame point, local
    /// NED.
    fn normal(&self, point: DVec3) -> DVec3 {
        let arm = self.att * point;
        let height = |north: f64, east: f64| {
            let at = self.local.offset(arm + DVec3::new(north, east, 0.0));
            (self.ground)(at.lat, at.lon)
        };
        let rise_north = (height(SLOPE_BASE, 0.0) - height(-SLOPE_BASE, 0.0)) / (2.0 * SLOPE_BASE);
        let rise_east = (height(0.0, SLOPE_BASE) - height(0.0, -SLOPE_BASE)) / (2.0 * SLOPE_BASE);
        DVec3::new(-rise_north, -rise_east, -1.0).normalize()
    }
}

/// One contact that touches: its lever arm and force, local NED, and
/// how its tyre's deflection is changing.
struct Touch {
    arm: DVec3,
    force: DVec3,
    feed: DVec2,
    decay: DVec2,
}

fn contact_force(m: &Motion, c: &Controls, contact: &Contact, deflection: DVec2, gravity: f64) -> Option<Touch> {
    let depth = m.depth(contact.pos);
    if depth <= 0.0 {
        return None;
    }
    let out = m.normal(contact.pos);
    let arm = m.att * contact.pos;
    let vel = m.vel + m.att * m.omega.cross(contact.pos);
    // Compression and its rate are measured square to the ground.
    let compression = depth * -out.z;
    let normal = (contact.spring(compression) - contact.damping * vel.dot(out)).max(0.0);

    // Wheel heading on the ground plane, steered for the nose wheel.
    let (sin_s, cos_s) = (c.yaw.clamp(-1.0, 1.0) * contact.steer_max).sin_cos();
    let heading = m.att * DVec3::new(cos_s, sin_s, 0.0);
    let forward = (heading - out * heading.dot(out)).normalize_or_zero();
    let right = forward.cross(out);
    let slip = DVec2::new(vel.dot(forward), vel.dot(right));

    // The tyre's stiffness is such that it gives all its side friction
    // at the deflection of the full slip angle.
    let most = DVec2::new(contact.mu_roll + contact.mu_brake * c.brake.clamp(0.0, 1.0), contact.mu_side) * normal;
    let full_side = RELAXATION_LENGTH * FULL_SLIP_ANGLE.tan();
    let stiffness = contact.mu_side * normal / full_side;
    // The damping is for a tyre standing still; one that rolls sheds its
    // deflection by rolling.
    let damping = 2.0 * TYRE_DAMPING * (stiffness * normal / gravity).sqrt() / (1.0 + slip.x * slip.x);
    let grip = |i: usize| (-stiffness * deflection[i] - damping * slip[i]).clamp(-most[i], most[i]);
    // Deflections at which each direction slides.
    let full = most / stiffness.max(1e-9);
    let decay = DVec2::new(
        slip.x.abs() / full.x.max(1e-9),
        slip.x.abs() / RELAXATION_LENGTH + slip.y.abs() / full.y.max(1e-9),
    );

    Some(Touch {
        arm,
        force: forward * grip(0) + right * grip(1) + out * normal,
        feed: slip,
        decay,
    })
}

/// A tyre's deflection a step later: fed at `feed`, relaxing at `decay`.
/// Off the ground it springs back at once.
pub fn tyre_after(deflection: DVec2, feed: DVec2, decay: DVec2, touching: bool, dt: f64) -> DVec2 {
    if !touching {
        return DVec2::ZERO;
    }
    // Backward Euler, which is stable however fast the wheel rolls.
    (deflection + feed * dt) / (DVec2::ONE + decay * dt)
}

/// How far each of the aircraft's contact points is below the ground, m,
/// measured straight down, in the order of `Aircraft::contacts`. Negative
/// for a point clear of the ground.
pub fn contact_depths(ac: &Aircraft, earth: &Earth, s: &State) -> Vec<f64> {
    let local = geodesy::local(s.pos);
    let to_ned = local.frame.conjugate();
    let m = Motion {
        local: &local,
        ground: earth.ground,
        att: to_ned * s.att,
        vel: to_ned * s.vel,
        omega: s.omega,
    };
    ac.contacts.iter().map(|k| m.depth(k.pos)).collect()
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
    let hull_hit = ac.hull.points.iter().any(|&p| m.depth(p) > 0.0)
        || crate::obstacle::hit(earth.obstacles, ac.hull.points.iter().map(|&p| s.pos + s.att * p));
    let collapsed = ac
        .contacts
        .iter()
        .any(|k| !(k.retracts && s.gear > 0.0) && m.depth(k.pos) > k.max_compression);

    let gravity = geodesy::gravity::normal_gravity(s.pos).length();
    let mut loads = GroundLoads { crashed: hull_hit || collapsed, ..GroundLoads::default() };
    for (i, k) in ac.contacts.iter().enumerate().take(MAX_CONTACTS) {
        if k.retracts && s.gear > 0.0 {
            continue;
        }
        if let Some(touch) = contact_force(&m, c, k, s.tyres[i], gravity) {
            loads.force += local.frame * touch.force;
            loads.moment += m.att.conjugate() * touch.arm.cross(touch.force);
            loads.on_ground = true;
            loads.tyre_feed[i] = touch.feed;
            loads.tyre_decay[i] = touch.decay;
            loads.touching[i] = true;
        }
    }
    loads
}

/// Which contacts touch the ground.
pub fn touching(loads: &GroundLoads, i: usize) -> bool {
    loads.touching[i]
}
