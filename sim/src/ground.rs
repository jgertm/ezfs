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
//! **Wet ground.** While it rains the brakes hold with no more than the wet
//! runway's friction (`wet`).
//!
//! Along the wheel the same, without the rolling term: a free wheel
//! turns, so only rolling resistance and the brakes hold it, and they
//! hold a standing aircraft like a spring until the force passes what
//! they can give.

use glam::{DQuat, DVec2, DVec3};

use crate::aircraft::{Aircraft, Contact};
use crate::damage::Part;
use crate::earth::{Earth, Extent, Surface};
use crate::atmosphere::G0;
use crate::structure::ULTIMATE;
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
/// The rain from which the ground begins to be wet and from which it is, mm/h.
/// A choice: a gauge's least, and a light shower.
const WETS: (f64, f64) = (0.1, 0.5);

/// The most a braked tyre holds with on a wet, smooth runway at a ground speed
/// of `speed` m/s, over its load: 14 CFR 25.109(c)(1) for a tyre at 100 psi,
/// from which a tyre at 50 psi or 200 differs by a fifth at most below
/// 100 knots, times the 0.50 of (c)(2), the middle one of its three anti-skid
/// systems, taken for a pilot's foot too. A 172's roll is then 1.3 times the
/// dry one, as the CAA's 15 % on the whole landing distance has it (UK
/// Reg (EU) 965/2012, GM1 CAT.POL.A.435).
fn wet(speed: f64) -> f64 {
    let v = (speed.abs() / 0.514444 / 100.0).min(2.0);
    0.50 * (((-0.0437 * v + 0.320) * v - 0.805) * v + 0.804)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GroundLoads {
    /// ECEF, N.
    pub force: DVec3,
    /// About the centre of gravity, body frame, N m.
    pub moment: DVec3,
    pub on_ground: bool,
    /// A point of the hull is in the ground, or a leg has no travel left:
    /// the end of an aircraft that does not break.
    pub crashed: bool,
    /// Which contacts bear more than breaks them (`bears`).
    pub broken: [bool; MAX_CONTACTS],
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
    water: Extent<'a>,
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

    /// The same for a contact, which water does not bear: a wheel goes in.
    fn stands(&self, point: DVec3) -> f64 {
        let depth = self.depth(point);
        let at = self.local.offset(self.att * point);
        if depth > 0.0 && (self.water)(at.lat, at.lon) { 0.0 } else { depth }
    }
}

/// The unit vector out of the ground at a place `arm` from `local`, NED.
pub(crate) fn normal(ground: Surface, local: &Local, arm: DVec3) -> DVec3 {
    let height = |north: f64, east: f64| {
        let at = local.offset(arm + DVec3::new(north, east, 0.0));
        ground(at.lat, at.lon)
    };
    let rise_north = (height(SLOPE_BASE, 0.0) - height(-SLOPE_BASE, 0.0)) / (2.0 * SLOPE_BASE);
    let rise_east = (height(0.0, SLOPE_BASE) - height(0.0, -SLOPE_BASE)) / (2.0 * SLOPE_BASE);
    DVec3::new(-rise_north, -rise_east, -1.0).normalize()
}

/// One contact that touches: its lever arm and force, local NED, and
/// how its tyre's deflection is changing.
struct Touch {
    arm: DVec3,
    force: DVec3,
    /// The part of it square to the ground, N.
    normal: f64,
    feed: DVec2,
    decay: DVec2,
}

fn contact_force(m: &Motion, steer: f64, brake: f64, contact: &Contact, deflection: DVec2, gravity: f64, wetness: f64) -> Option<Touch> {
    let depth = m.stands(contact.pos);
    if depth <= 0.0 {
        return None;
    }
    let arm = m.att * contact.pos;
    let out = normal(m.ground, m.local, arm);
    let vel = m.vel + m.att * m.omega.cross(contact.pos);
    // Compression and its rate are measured square to the ground.
    let compression = depth * -out.z;
    let normal = (contact.spring(compression) - contact.damping * vel.dot(out)).max(0.0);

    // Wheel heading on the ground plane, steered for the nose wheel.
    let (sin_s, cos_s) = (steer.clamp(-1.0, 1.0) * steering(contact, vel.length())).sin_cos();
    let heading = m.att * DVec3::new(cos_s, sin_s, 0.0);
    let forward = (heading - out * heading.dot(out)).normalize_or_zero();
    let right = forward.cross(out);
    let slip = DVec2::new(vel.dot(forward), vel.dot(right));

    // The tyre's stiffness is such that it gives all its side friction
    // at the deflection of the full slip angle.
    let dry = contact.mu_brake * brake;
    let braked = if wetness > 0.0 { dry + wetness * (dry.min(wet(slip.x)) - dry) } else { dry };
    let most = DVec2::new(contact.mu_roll + braked, contact.mu_side) * normal;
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
        normal,
        feed: slip,
        decay,
    })
}

/// The steering angle of full pedal at a speed over the ground, rad.
pub fn steering(contact: &Contact, speed: f64) -> f64 {
    /// Where the tiller's part begins to fall and where it has gone, m/s: a
    /// brisk taxi and an early take-off run. Estimates.
    const TAXI: (f64, f64) = (5.0, 20.0);
    let tiller = ((TAXI.1 - speed) / (TAXI.1 - TAXI.0)).clamp(0.0, 1.0);
    contact.steer_max + contact.tiller.map_or(0.0, |most| (most - contact.steer_max) * tiller)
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
        water: earth.water,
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
        water: earth.water,
        att: to_ned * s.att,
        vel: to_ned * s.vel,
        omega: s.omega,
    };
    let mut hull = ac.hull.points.iter().zip(&ac.hull_parts).filter(|&(_, &part)| part == Part::Fuselage || !s.damage.gone(part)).map(|(&p, _)| p);
    let carries = |k: &Contact| !(k.retracts && s.gear > 0.0) && !(k.part().is_gear() && s.damage.gone(k.part()));
    let hull_hit = hull.any(|p| m.depth(p) > 0.0);
    let collapsed = ac
        .contacts
        .iter()
        .any(|k| carries(k) && m.stands(k.pos) > k.max_compression);

    let gravity = geodesy::gravity::normal_gravity(s.pos).length();
    let wetness = ((s.around.rain(s.time) - WETS.0) / (WETS.1 - WETS.0)).clamp(0.0, 1.0);
    let mut loads = GroundLoads { crashed: hull_hit || collapsed, ..GroundLoads::default() };
    for (i, k) in ac.contacts.iter().enumerate().take(MAX_CONTACTS) {
        if !carries(k) {
            continue;
        }
        if let Some(touch) = contact_force(&m, c.yaw, c.brake.clamp(0.0, 1.0).max(s.autobrake), k, s.tyres[i], gravity, wetness) {
            loads.force += local.frame * touch.force;
            loads.moment += m.att.conjugate() * touch.arm.cross(touch.force);
            loads.on_ground = true;
            loads.tyre_feed[i] = touch.feed;
            loads.tyre_decay[i] = touch.decay;
            loads.touching[i] = true;
            loads.broken[i] = touch.normal > ac.bears[i] || m.depth(k.pos) > k.max_compression;
        }
    }
    loads
}

/// The speed of the descent that a landing gear is made for, m/s: 14 CFR
/// 23.473(d), 4.4 (W/S)^(1/4) ft/s in lb/ft^2, from 7 to 10 ft/s.
fn sink(mass: f64, wing_area: f64) -> f64 {
    const POUND_PER_SQUARE_FOOT: f64 = 4.882_43;
    (4.4 * (mass / wing_area / POUND_PER_SQUARE_FOOT).powf(0.25)).clamp(7.0, 10.0) * 0.3048
}

/// The load that breaks each contact of an aircraft of this mass, N: 1.5
/// times (14 CFR 23.303) the most in a landing at `sink`, the wing with two
/// thirds of the weight (23.473(e)). A main leg takes half of the aircraft,
/// and the one on the centreline what stands on it, or 2.25 times its load
/// at rest if that is more (23.499(a)). A skid bears all its travel.
///
/// A transport has a design landing mass, `landing`, and 14 CFR 25.473: 10
/// ft/s, with a lift of the whole weight. A helicopter has no wing: 14 CFR
/// 27.725, a drop of 13 inches with the same two thirds.
pub(crate) fn bears(mass: f64, landing: Option<f64>, wing_area: Option<f64>, contacts: &[Contact]) -> Vec<f64> {
    let (mass, sink, lift) = landing.map_or((mass, wing_area.map_or((2.0 * G0 * 13.0 * 0.0254).sqrt(), |area| sink(mass, area)), 2.0 / 3.0), |m| (m, 3.048, 1.0));
    const STEP: f64 = 1e-4;
    let hardest = |k: &Contact, mass: f64, sink: f64| {
        let (mut x, mut v, mut most) = (0.0, sink, 0.0f64);
        while v > 0.0 {
            let force = k.spring(x) + k.damping * v;
            most = most.max(force);
            v += (G0 * (1.0 - lift) - force / mass) * STEP;
            x += v * STEP;
        }
        most
    };
    let main = contacts.iter().find(|k| matches!(k.part(), Part::LeftGear | Part::RightGear)).map_or(0.0, |k| k.pos.x);
    let load = |k: &Contact| match k.part() {
        Part::Fuselage => f64::INFINITY,
        Part::CentreGear => {
            let share = mass * (main / (main - k.pos.x)).clamp(0.02, 0.5);
            hardest(k, share, sink).max(2.25 * share * G0)
        }
        _ => hardest(k, 0.5 * mass, sink),
    };
    contacts.iter().map(|k| ULTIMATE * load(k)).collect()
}

/// Which contacts touch the ground.
pub fn touching(loads: &GroundLoads, i: usize) -> bool {
    loads.touching[i]
}
