//! What the airframe bears, and what breaks past it.
//!
//! `Structure` holds the limits that the aircraft's handbook publishes.
//! Up to a limit nothing happens. The rule after it is that of 14 CFR
//! 23.303 and 23.305: a structure bears its limit load without a permanent
//! bend, and 1.5 times it for three seconds without a failure. So a part
//! that bears more than its limit stays bent, and loses up to `BENT` of its
//! work. From `ULTIMATE` times the limit it fails, in three seconds there
//! and at once at `AT_ONCE`. A part that was damaged before bears less.
//!
//! - A wing bears the lift that bends it at its root. The limit holds for
//!   a load that is the same on both sides; in a roll one wing bears more.
//! - The flaps bear the pressure of the air at their position's limit
//!   speed, and a load factor of their own if the handbook gives one.
//! - The gear bears that of its limit speed while it is not up.
//! - A main rotor bears its highest speed: the pull on its blades goes with
//!   the square of it. It bears the limit load factor too.
//! - Past the dive speed the control surfaces and then the tail flutter,
//!   and break after some seconds: the faster, the sooner.

use serde::{Deserialize, Serialize};

use crate::aircraft::Aircraft;
use crate::atmosphere::{G0, SEA_LEVEL_DENSITY};
use crate::damage::{Damage, Part};
use crate::state::State;

/// The limits, `[structure]` in flight.toml. Speeds are equivalent
/// airspeeds, m/s: the air's pressure is what the limits are about.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Structure {
    /// The limit load factors, up and down (negative), at `mass` or less,
    /// kg. The wing bears the same weight of a heavier aircraft, at a
    /// smaller load factor.
    pub load_factor: [f64; 2],
    pub mass: f64,
    /// Never to be exceeded.
    pub never_exceed: f64,
    #[serde(default)]
    pub never_exceed_mach: Option<f64>,
    /// The speed that the aircraft is free of flutter to; `None` where it
    /// is not published: see `DIVE`.
    #[serde(default)]
    pub dive: Option<f64>,
    #[serde(default)]
    pub dive_mach: Option<f64>,
    /// `[flap position, speed]`: the limit up to each position, the
    /// farthest last.
    pub flaps: Vec<[f64; 2]>,
    /// The limit load factor with the flaps out.
    #[serde(default)]
    pub flaps_load_factor: Option<f64>,
    /// The design landing mass of a transport, kg: its gear bears what 14
    /// CFR 25.473 asks at that mass (`ground::bears`).
    #[serde(default)]
    pub landing_mass: Option<f64>,
    /// With the gear not up. `None` for fixed gear.
    #[serde(default)]
    pub gear: Option<f64>,
}

impl Structure {
    /// The limit speed of the flaps at a position, m/s; None with them up.
    pub fn flap_limit(&self, flap: f64) -> Option<f64> {
        let at_least = self.flaps.iter().find(|[at, _]| flap <= at + OUT).or(self.flaps.last());
        at_least.filter(|_| flap > OUT).map(|[_, v]| *v)
    }
}

/// The dive speed over the speed never to be exceeded: 14 CFR 23.1505
/// lets the second be 0.9 of the first at the most.
const DIVE: f64 = 1.0 / 0.9;

/// The load that breaks a part over its limit load: 14 CFR 23.303.
pub const ULTIMATE: f64 = 1.5;

/// How long a part bears its ultimate load, s: 14 CFR 23.305(b); and the
/// load over the limit that it does not bear at all, an estimate.
const HOLDS: f64 = 3.0;
const AT_ONCE: f64 = 2.0;

/// How much of its work a part has lost that was loaded to just under its
/// ultimate load: an estimate.
const BENT: f64 = 0.1;

/// The strength of a part on the right over that of the left one, for no
/// two are the same: an estimate of the scatter of built structures. It
/// decides which one of a pair goes first.
const RIGHT: f64 = 1.03;

/// How long a surface that flutters lasts at `HARD_FLUTTER` times the
/// dive speed, s, and with which part of that rate each goes: estimates.
const FLUTTER_TIME: f64 = 3.0;
const HARD_FLUTTER: f64 = 1.1;
const FLUTTER: [(Part, f64); 6] =
    [(Part::LeftAileron, 1.0), (Part::RightAileron, 1.0 / RIGHT), (Part::Elevator, 0.6), (Part::Rudder, 0.5), (Part::LeftTail, 0.3), (Part::RightTail, 0.3 / RIGHT)];

/// Out by less than this, flaps and gear count as in: a share of their
/// travel.
const OUT: f64 = 0.02;

/// How hard the airframe is loaded, each as a share of its limit: past 1
/// it bends, or is too fast.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Strain {
    /// The left and the right wing.
    pub wings: [f64; 2],
    pub flaps: f64,
    pub gear: f64,
    /// The speed over the speed never to be exceeded, and over the dive
    /// speed.
    pub speed: f64,
    pub dive: f64,
    /// A helicopter's main rotor.
    #[serde(default)]
    pub rotor: f64,
}

/// `load`: the lift over the weight, up; `qbar`: the air's dynamic
/// pressure, Pa.
pub fn strain(ac: &Aircraft, s: &State, load: f64, qbar: f64, mach: f64) -> Strain {
    let Some(limits) = &ac.structure else { return Strain::default() };
    let speed = (2.0 * qbar / SEA_LEVEL_DENSITY).sqrt();
    let heavy = (crate::mass::properties(ac, s).mass / limits.mass).max(1.0);
    let whole = load * heavy / limits.load_factor[usize::from(load < 0.0)];
    let helicopter = ac.helicopter.as_ref().filter(|_| !s.damage.gone(Part::MainRotor));
    let rotor = helicopter.map_or(0.0, |h| (s.rotors.speed / h.description.main.limits[1]).powi(2).max(whole));
    let wings = if ac.helicopter.is_some() { [0.0; 2] } else { sides(ac, s).map(|side| whole * side) };
    let out = s.flap > OUT;
    let flaps = limits.flap_limit(s.flap).map_or(0.0, |v| (speed / v).powi(2)).max(limits.flaps_load_factor.filter(|_| out).map_or(0.0, |n| load / n));
    let gear = limits.gear.filter(|_| ac.gear_time.is_some() && s.gear < 1.0 - OUT).map_or(0.0, |v| (speed / v).powi(2));
    let over = |m: Option<f64>| m.map_or(0.0, |m| mach / m);
    let never = (speed / limits.never_exceed).max(over(limits.never_exceed_mach));
    // A helicopter's speed ends where its blades stall.
    let flutters = if ac.helicopter.is_some() { 0.0 } else { 1.0 };
    let dive = flutters * (speed / limits.dive.unwrap_or(limits.never_exceed * DIVE)).max(over(limits.dive_mach.or(limits.never_exceed_mach.map(|m| m * DIVE))));
    Strain { wings, flaps, gear, speed: never, dive, rotor }
}

/// How the lift that bends the wings is shared, each side over the mean
/// of both: from the circulations and their arms.
fn sides(ac: &Aircraft, s: &State) -> [f64; 2] {
    if s.damage.gone(Part::LeftWing) || s.damage.gone(Part::RightWing) {
        return [1.0; 2];
    }
    let bends = ac.strips.iter().zip(&s.circulation).filter(|(strip, _)| strip.main).fold([0.0; 2], |mut sum: [f64; 2], (strip, gamma)| {
        let width = (strip.horseshoe.b - strip.horseshoe.a).y.abs();
        sum[usize::from(strip.at.y > 0.0)] += gamma * width * strip.at.y.abs();
        sum
    });
    let mean = 0.5 * (bends[0] + bends[1]);
    if mean.abs() < 1e-9 { [1.0; 2] } else { bends.map(|b| (b / mean).clamp(0.0, 2.0)) }
}

/// The damage after `dt` seconds under a strain.
pub fn after_strain(ac: &Aircraft, d: Damage, strain: &Strain, dt: f64) -> Damage {
    if strain.wings.iter().chain([&strain.flaps, &strain.gear, &strain.dive, &strain.rotor]).all(|&share| share <= 1.0) {
        return d;
    }
    let bears = [
        (Part::LeftWing, strain.wings[0], 1.0),
        (Part::RightWing, strain.wings[1], RIGHT),
        (Part::LeftFlap, strain.flaps, 1.0),
        (Part::RightFlap, strain.flaps, RIGHT),
        (Part::LeftGear, strain.gear, 1.0),
        (Part::RightGear, strain.gear, RIGHT),
        (Part::CentreGear, strain.gear, RIGHT),
        (Part::MainRotor, strain.rotor, 1.0),
    ];
    let bent = bears.into_iter().filter(|&(part, share, strength)| share > strength && !d.gone(part)).fold(d, |mut d, (part, share, strength)| {
        let share = share / strength;
        let worn = &mut d.worn[part as usize];
        *worn = worn.max(BENT * ((share - 1.0) / (ULTIMATE - 1.0)).min(1.0));
        // What a bend itself took does not count against the strength.
        let share = share / (1.0 - (*worn - BENT).max(0.0)).max(1e-3);
        if share < ULTIMATE {
            return d;
        }
        let left = ((AT_ONCE - share) / (AT_ONCE - ULTIMATE)).max(0.0);
        d.struck(ac, part, (dt / (HOLDS * left * left).max(1e-9)).min(1.0))
    });
    if strain.dive <= 1.0 {
        return bent;
    }
    let rate = (strain.dive - 1.0) / (HARD_FLUTTER - 1.0) / FLUTTER_TIME;
    FLUTTER.into_iter().filter(|(part, _)| !bent.gone(*part)).fold(bent, |d, (part, share)| d.struck(ac, part, share * rate * dt))
}

/// The load factor of the air's force on the airframe: unlike a g meter's,
/// it has nothing of the ground's.
pub(crate) fn load(ac: &Aircraft, s: &State, force: glam::DVec3) -> f64 {
    -force.z / (crate::mass::properties(ac, s).mass * G0)
}
