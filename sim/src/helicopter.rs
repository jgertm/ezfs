//! A helicopter with one main rotor and a tail rotor: the loads of both,
//! and the engine, the freewheel and the governor that turn them.
//!
//! **Blades.** Each rotor is blade elements over the radius and round the
//! disc, averaged over a turn, so a trimmed flight is steady and any number
//! of blades is data. The section model is that of the wings (`section`): the
//! retreating blade stalls, and the air meets its root from behind.
//!
//! **Flapping.** The blades hang on a hinge at the shaft: a teetering hub, or
//! a hinge at the centre. The hub then takes no moment, and all control of
//! the airframe is the tilt of the thrust. The flapping is
//! `a0 - a1 cos(psi) - b1 sin(psi)`, psi from the tail the way the blades
//! turn. The disc is a gyroscope: with M the flapping moment of the air on a
//! blade of flapping inertia I at a rotor speed W, the disc turns in space at
//!
//!     da1/dt + q = M_sin / (2 W I),    db1/dt + p = -M_cos / (2 W I)
//!
//! which is R. T. N. Chen, NASA TM-78575 (1979), without the nutation, whose
//! frequency is twice the rotor's. The air's resistance to that turning is
//! solved with it, in terms of the Lock number: from it come the lag of the
//! disc behind the stick (16 / (Lock number x W)) and a part of the coupling
//! between pitch and roll. The same assumptions are in the piloted
//! simulation of P. D. Talbot, B. E. Tinling, W. A. Decker and R. T. N.
//! Chen, NASA TM-84281 (1982).
//!
//! **Inflow.** The induced velocity is a mean and a gradient across the disc,
//! both states: the three-state model of D. M. Pitt and D. A. Peters
//! (Vertica 5, 1981), with the mass flow of D. A. Peters and N. HaQuang
//! ("Dynamic Inflow for Practical Applications", J. AHS 33(4), 1988). The
//! mean heads for momentum theory, and in a descent for the model of the
//! vortex ring state of W. Johnson, NASA TP-2005-213477, tables 3 and 4,
//! with its time constant of 0.7 / inflow ratio revolutions: there the
//! inflow grows faster than the descent, so the descent runs away.
//!
//! **Ground effect.** I. C. Cheeseman and W. E. Bennett, ARC R&M 3021 (1955):
//! at the same power the ground takes (R / 4z)^2 / (1 + (V / v)^2) of the
//! inflow.
//!
//! **Drive.** The engine and the rotors have speeds of their own. A
//! freewheel joins them: the engine can drive the rotors and not brake them.
//!
//! Not modelled: hinges away from the shaft and hingeless hubs, the coupling
//! of the pitch with the flapping, the shaking of each blade's passage, the
//! flapping of the tail rotor, the main rotor's tip vortices in the tail
//! rotor, blade twist under load, and dynamic stall. What the tail rotor and
//! the fins cost each other and the main rotor is a number in the data.

use std::f64::consts::{FRAC_2_PI, PI, TAU};

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::aero::{AirData, GroundPlane, Loads};
use crate::atmosphere::Air;
use crate::section::{FlapEffect, Section, shock_drag, smooth};
use crate::state::Controls;

/// Elements along a blade and positions round the disc.
const ELEMENTS: usize = 8;
const AZIMUTHS: usize = 12;

/// Below this rotor speed, rad/s, the blades no longer fly: it keeps the
/// flapping of a rotor that stops finite.
const FLIES: f64 = 5.0;

/// How fast a hand turns the grip, 1/s of the throttle's whole opening: an
/// estimate.
const TWIST: f64 = 2.0;

/// How far past its stop the hub can lean on the mast, over the stop.
const LEANS: f64 = 1.2;

/// The starter's torque at rest, N m at the crankshaft, and the engine speed
/// where it lets go, rad/s: estimates.
const STARTER: f64 = 90.0;
const STARTS: f64 = 60.0;

/// One station along a blade: `[radius, chord, twist]`, m, m, rad. The twist
/// is from the pitch at three quarters of the radius.
pub type Station = [f64; 3];

/// The blades of a rotor.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blades {
    /// Centre of the disc, body axes.
    pub hub: DVec3,
    /// Unit vector along the shaft, the way the thrust goes.
    pub axis: DVec3,
    /// Tip radius, m.
    pub radius: f64,
    pub blades: u32,
    /// From the root cut-out to the tip, with straight lines between.
    pub stations: Vec<Station>,
    /// Name of the blade's section, and its thickness over its chord.
    pub section: String,
    pub thickness: f64,
    /// The inflow over momentum theory's, for its uneven spread.
    pub induced_factor: f64,
    /// Moment of inertia of one blade about its flapping hinge, kg m^2.
    pub inertia: f64,
}

/// The main rotor and what the pilot's hand moves on it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Main {
    pub blades: Blades,
    /// +1 if it turns counterclockwise seen from above, -1 otherwise.
    pub direction: f64,
    /// Blade pitch at three quarters of the radius with the collective down
    /// and up, rad.
    pub collective: [f64; 2],
    /// Tilt of the swashplate at the cyclic's stops, rad: `[aft, forward]`
    /// and `[left, right]`, each from level and positive.
    pub fore: [f64; 2],
    pub side: [f64; 2],
    /// The flapping at which the hub meets the mast, rad.
    pub stop: f64,
    /// Rotor speeds, rad/s: the one that the instrument shows as 100 %, the
    /// least and the most without power, and the one below which the horn
    /// and the light come on.
    pub rated: f64,
    pub limits: [f64; 2],
    pub warning: f64,
}

/// The tail rotor. Its axis is the way its thrust pushes the tail.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tail {
    pub blades: Blades,
    /// Blade pitch at the left and the right pedal's stop, rad.
    pub pitch: [f64; 2],
    /// Its speed over the main rotor's.
    pub gear: f64,
    /// The part of its thrust in the hover that a fin in its stream takes
    /// back.
    pub fin: f64,
}

/// What turns the rotors.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transmission {
    /// The engine's speed over the main rotor's.
    pub gear: f64,
    /// Moment of inertia of what turns with the engine, kg m^2.
    pub inertia: f64,
    /// Power lost in the belts and the gears, of what goes through them.
    pub loss: f64,
    /// Power of the cooling fan and the alternator at the governed speed, W.
    pub accessories: f64,
}

/// The throttle: a twist grip on the collective, a linkage that opens it as
/// the collective comes up, and a governor that turns the grip.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Throttle {
    /// The throttle's opening that the collective adds: `[collective, opening]`,
    /// with straight lines between.
    pub correlator: [[f64; 2]; 4],
    /// The engine speed that the governor holds, rad/s, and the part of it
    /// above which it works.
    pub speed: f64,
    pub active: f64,
    /// How fast it turns the grip, 1/s for each part of the speed that is
    /// missing; the time over which it looks ahead, s; and the most, 1/s.
    pub gain: f64,
    pub ahead: f64,
    pub rate: f64,
}

/// `[helicopter]` of an aircraft's file.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Description {
    pub main: Main,
    pub tail: Tail,
    pub transmission: Transmission,
    pub throttle: Throttle,
}

impl Description {
    pub(crate) fn shift(&mut self, by: DVec3) {
        self.main.blades.hub += by;
        self.tail.blades.hub += by;
    }
}

/// The rotors in the simulation's state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rotors {
    /// Speed of the main rotor, rad/s.
    pub speed: f64,
    /// How far the main and the tail rotor have turned, rad, less whole turns.
    pub angle: [f64; 2],
    /// The disc's tilt from the shaft, rad: back (a1), and b1, down on the
    /// side where the blades go forward.
    pub tilt: DVec2,
    pub coning: f64,
    /// The main rotor's inflow, m/s: the mean, and what the tip's has more,
    /// forward and right.
    pub inflow: DVec3,
    pub tail_inflow: f64,
    /// The twist grip: the opening it adds to the correlator's, -1 to 1.
    pub grip: f64,
    /// Where the cyclic is, forward and right, and the right pedal, -1 to 1.
    pub cyclic: DVec2,
    pub pedal: f64,
}

impl Rotors {
    /// The same rotors at the speed that the governor holds; at rest for an
    /// aircraft that has none.
    pub(crate) fn turning(self, ac: &crate::aircraft::Aircraft) -> Rotors {
        Rotors { speed: ac.helicopter.as_ref().map_or(0.0, Helicopter::governed), ..self }
    }
}

/// A blade element, ready to evaluate.
#[derive(Clone, Copy, Debug, Default)]
struct Element {
    radius: f64,
    chord: f64,
    twist: f64,
    width: f64,
}

/// The blades of a rotor, cut into elements.
#[derive(Clone, Debug)]
pub struct Disc {
    pub hub: DVec3,
    /// Up along the shaft, and forward and right square to it.
    pub up: DVec3,
    pub forward: DVec3,
    pub right: DVec3,
    pub radius: f64,
    pub blades: f64,
    direction: f64,
    pub inertia: f64,
    induced_factor: f64,
    thickness: f64,
    section: Section,
    /// The lift of an element for its angle, 1/rad, at the Mach number of the
    /// blade's middle in most rotors.
    slope: f64,
    elements: [Element; ELEMENTS],
}

/// How the blades of a disc are set and move.
#[derive(Clone, Copy, Debug, Default)]
struct Setting {
    /// Rad/s through the air, about the shaft.
    speed: f64,
    pitch: f64,
    /// Swashplate tilt, forward and right, rad.
    cyclic: DVec2,
    tilt: DVec2,
    coning: f64,
    inflow: DVec3,
}

/// What the air does to a disc over a turn.
#[derive(Clone, Copy, Debug, Default)]
pub struct Work {
    /// Force on the hub, along `forward`, `right` and `up`, N.
    pub force: DVec3,
    /// Torque against the rotation, N m.
    pub torque: f64,
    /// Flapping moment on one blade, N m: the mean, and its parts with
    /// cos(psi) and sin(psi).
    pub flapping: DVec3,
    /// Part of the disc's lifting area whose flow is separated.
    pub stalled: f64,
}

/// Something that heads for a value at a rate, 1/s.
#[derive(Clone, Copy, Debug, Default)]
pub struct Heading<T> {
    pub target: T,
    pub rate: f64,
}

impl Disc {
    fn new(b: &Blades, direction: f64, section: Section) -> Result<Disc, String> {
        if b.stations.len() < 2 || b.stations.windows(2).any(|w| w[1][0] <= w[0][0]) {
            return Err("a rotor's blade needs two stations or more, from the root out".into());
        }
        let up = b.axis.normalize();
        let along = if up.x.abs() < 0.9 { DVec3::X } else { DVec3::NEG_Z };
        let forward = (along - up * along.dot(up)).normalize();
        let at = |r: f64| {
            let i = b.stations.windows(2).position(|w| r <= w[1][0]).unwrap_or(b.stations.len() - 2);
            let ([r0, c0, t0], [r1, c1, t1]) = (b.stations[i], b.stations[i + 1]);
            let k = (r - r0) / (r1 - r0);
            (c0 + k * (c1 - c0), t0 + k * (t1 - t0))
        };
        let root = b.stations[0][0];
        let width = (b.radius - root) / ELEMENTS as f64;
        let elements = std::array::from_fn(|i| {
            let radius = root + (i as f64 + 0.5) * width;
            let (chord, twist) = at(radius);
            Element { radius, chord, twist, width }
        });
        let lift = |alpha: f64| section.coefficients(alpha, 0.45, 2e6, 1.0, &FlapEffect::default()).lift;
        let slope = (lift(0.05) - lift(-0.05)) / 0.1;
        Ok(Disc {
            hub: b.hub,
            up,
            forward,
            // Body axes are forward, right, down.
            right: forward.cross(up),
            radius: b.radius,
            blades: f64::from(b.blades),
            direction,
            inertia: b.inertia,
            induced_factor: b.induced_factor,
            thickness: b.thickness,
            section,
            slope,
            elements,
        })
    }

    /// A place of the disc's edge, body axes: `angle` rad round it from the
    /// front to the right, with the blades where they flap.
    pub fn edge(&self, angle: f64, now: &Rotors) -> DVec3 {
        let (sin, cos) = angle.sin_cos();
        // The angle of a blade there, from the tail the way they turn.
        let flap = now.coning + now.tilt.x * cos - now.tilt.y * self.direction * sin;
        self.hub + (self.forward * cos + self.right * sin + self.up * flap) * self.radius
    }

    pub fn area(&self) -> f64 {
        PI * self.radius * self.radius
    }

    /// A vector's parts along `forward`, `right` and `up`.
    fn parts(&self, v: DVec3) -> DVec3 {
        DVec3::new(v.dot(self.forward), v.dot(self.right), v.dot(self.up))
    }

    fn whole(&self, v: DVec3) -> DVec3 {
        self.forward * v.x + self.right * v.y + self.up * v.z
    }

    /// The work of the blades in air that moves at `flow` past the hub, in
    /// the disc's own axes.
    fn work(&self, air: &Air, flow: DVec3, set: &Setting) -> Work {
        let none = FlapEffect::default();
        let mut sum = Work::default();
        let mut lifting = 0.0;
        // The part of the lift that the flow round the tip leaves (Prandtl).
        let through = (set.inflow.x - flow.z).abs();
        let tip: [f64; ELEMENTS] = std::array::from_fn(|i| {
            let r = self.elements[i].radius;
            let sin = through / through.hypot(set.speed * r).max(1e-6);
            let f = 0.5 * self.blades * (self.radius - r) / (r * sin.max(1e-3));
            FRAC_2_PI * (-f).exp().min(1.0).acos()
        });
        for k in 0..AZIMUTHS {
            let (sin, cos) = ((k as f64 + 0.5) * TAU / AZIMUTHS as f64).sin_cos();
            // Out along the blade and the way it moves, forward and right.
            let out = DVec2::new(-cos, self.direction * sin);
            let way = DVec2::new(sin, self.direction * cos);
            let level = DVec2::new(flow.x, flow.y);
            let (outward, headwind) = (level.dot(out), level.dot(way));
            let flap = set.coning - set.tilt.x * cos - set.tilt.y * sin;
            let rising = set.speed * (set.tilt.x * sin - set.tilt.y * cos);
            let pitch = set.pitch - set.cyclic.x * sin - self.direction * set.cyclic.y * cos;
            let more = set.inflow.y * out.x + set.inflow.z * out.y;
            let (mut lift, mut drag, mut radial, mut flapping) = (0.0, 0.0, 0.0, 0.0);
            for (e, tip) in self.elements.iter().zip(&tip) {
                let along = set.speed * e.radius - headwind;
                let down = set.inflow.x + more * e.radius / self.radius - flow.z + e.radius * rising + flap * outward;
                let w2 = along * along + down * down;
                if w2 < 1e-6 {
                    continue;
                }
                let w = w2.sqrt();
                let mach = w / air.speed_of_sound;
                let alpha = pitch + e.twist - down.atan2(along);
                let attached = self.section.steady_attachment(alpha, mach, &none);
                let reynolds = air.density * w * e.chord / air.viscosity;
                let c = self.section.coefficients(alpha, mach, reynolds, attached, &none);
                let q = 0.5 * air.density * w * e.chord * e.width;
                let (l, d) = (q * c.lift * tip, q * (c.drag + shock_drag(self.thickness, c.lift, mach)));
                let normal = l * along - d * down;
                let against = l * down + d * along;
                lift += normal;
                drag += against;
                radial += d * outward - flap * normal;
                flapping += e.radius * normal;
                sum.torque += e.radius * against;
                let weight = e.chord * along.max(0.0).powi(2);
                lifting += weight;
                sum.stalled += weight * (1.0 - attached);
            }
            let level = out * radial - way * drag;
            sum.force += DVec3::new(level.x, level.y, lift);
            sum.flapping += flapping * DVec3::new(1.0, 2.0 * cos, 2.0 * sin);
        }
        let each = 1.0 / AZIMUTHS as f64;
        Work {
            force: sum.force * (each * self.blades),
            torque: sum.torque * each * self.blades,
            flapping: sum.flapping * each,
            stalled: sum.stalled / lifting.max(1e-9),
        }
    }

    /// Where the mean inflow heads, m/s, for a thrust in air that moves at
    /// `flow` past the hub, `height` above the ground.
    fn mean(&self, density: f64, flow: DVec3, now: f64, thrust: f64, height: Option<f64>) -> Heading<f64> {
        /// The least hover inflow to scale with, m/s: a rotor at no thrust.
        const LEAST: f64 = 0.3;
        let disc = 2.0 * density * self.area();
        let hover = (thrust.abs() / disc).sqrt().max(LEAST);
        let way = if thrust < 0.0 { -1.0 } else { 1.0 };
        let across = flow.x.hypot(flow.y);
        // Positive in a climb, for a rotor that lifts.
        let climb = -flow.z * way;
        let (v, ring) = induced_velocity(climb / hover, across / hover);
        let loaded = (thrust.abs() / (disc * hover * hover)).min(1.0);
        let ground = height.map_or(1.0, |z| {
            // The formula's limit is half a radius.
            let near = (self.radius / (4.0 * z.max(0.5 * self.radius))).powi(2);
            // It is the thrust's gain at the same power. At the same thrust
            // the induced velocity, P / T with P as T^1.5, falls by its
            // power of 1.5.
            (1.0 - near / (1.0 + (across / (climb + v * hover).abs().max(0.2 * hover)).powi(2))).powf(1.5)
        });
        let passing = across.hypot(climb + way * now).max(0.5 * hover);
        // Apparent mass 8 / (3 pi) rho A R.
        let quick = 2.0 * passing / (8.0 / (3.0 * PI) * self.radius);
        let slow = hover / (0.7 * TAU * self.radius);
        Heading { target: way * v * loaded * hover * self.induced_factor * ground, rate: quick + ring * (slow - quick) }
    }

    /// Where the inflow's gradient heads, m/s at the tip, forward and right.
    fn gradient(&self, density: f64, flow: DVec3, mean: f64, work: &Work) -> Heading<DVec2> {
        let level = DVec2::new(flow.x, flow.y);
        let across = level.length();
        let down = mean - flow.z;
        let hover = (work.force.z.abs() / (2.0 * density * self.area())).sqrt().max(0.3);
        let passing = across.hypot(down).max(0.5 * hover);
        let moved = ((across * across + down * (down + mean)) / passing).max(0.5 * hover);
        // The wake's angle from the shaft.
        let sin = (down.abs() / passing).min(1.0);
        let downstream = level.normalize_or_zero();
        // The moment that the lift has about the hub, by the side it is on.
        let (cos_part, sin_part) = (0.5 * self.blades * work.flapping.y, 0.5 * self.blades * work.flapping.z);
        let moment = DVec2::new(-cos_part, self.direction * sin_part);
        let mass_flow = density * self.area() * moved;
        let along = moment.dot(downstream);
        let steep = 4.0 / (1.0 + sin);
        let turned = (moment - downstream * (along * (1.0 - sin))) * (steep / (mass_flow * self.radius));
        let skewed = downstream * (15.0 * PI / 64.0 * ((1.0 - sin) / (1.0 + sin)).sqrt() * work.force.z / mass_flow);
        Heading { target: turned + skewed, rate: 45.0 * PI / 16.0 * moved / (self.radius * steep) }
    }
}

/// Induced velocity of a rotor, over the hover's, climbing at `z` and moving
/// across at `x`, both over it too; and how much of it is a vortex ring, 0 to
/// 1. Johnson's table 3, with the values of table 4.
fn induced_velocity(z: f64, x: f64) -> (f64, f64) {
    const A: f64 = -1.5;
    const B: f64 = -2.1;
    const C: f64 = 0.75;
    const D: f64 = -0.2;
    const N: f64 = -0.45;
    const X: f64 = -1.5;
    const E: f64 = -2.0;
    const M: f64 = 0.95;
    /// Inflow and climb together at N and at X.
    const AT_N: f64 = 0.85;
    const AT_X: f64 = 1.25;
    // Momentum theory between the ends of the baseline's polynomial.
    let base = |z: f64| -> (f64, f64) {
        if z >= 0.0 || x >= C {
            return momentum(z, x, z > -1.8);
        }
        let share = (x / C).powi(2);
        let a = A + 0.2 * share;
        let b = B + 0.2 * share;
        let b = if x > 0.5 * C { b + 0.7 * (a - b) * (2.0 * x / C - 1.0).powi(3) } else { b };
        if z >= a {
            return momentum(z, x, true);
        }
        if z <= b {
            return momentum(z, x, false);
        }
        // v = p z + q z^2 + r z^3 through both ends, with the slope at `a`.
        let (va, slope) = momentum(a, x, true);
        let vb = momentum(b, x, false).0;
        let (ga, gb) = (va / a, vb / b);
        // g(z) = v / z = p + q z + r z^2, and v' = g + z g'.
        let ga1 = (slope - ga) / a;
        let r = ((gb - ga) / (b - a) - ga1) / (b - a);
        let g = ga + ga1 * (z - a) + r * (z - a).powi(2);
        (g * z, g + z * (ga1 + 2.0 * r * (z - a)))
    };
    let (v, _) = base(z);
    if z >= D || x >= M {
        return (v, 0.0);
    }
    let share = (x / M).powi(2);
    let (middle, half) = (0.5 * (N + X), 0.5 * (N - X));
    let n = middle + half * (1.0 - share).powf(0.2);
    let far = middle - half * (1.0 - share).powf(1.5);
    let e = E + far - X;
    if z <= e {
        return (v, 0.0);
    }
    let fades = (1.0 - share.powi(3)).sqrt();
    // The increment and its slope at N and at X.
    let still = |z: f64| momentum(z, 0.0, true).0;
    let at_n = ((AT_N - (N + still(N))) * fades, -(1.0 + base(n).1));
    let at_x = ((AT_X - (X + still(X))) * fades, -(1.0 + base(far).1));
    let ring = fades * smooth(-z, -D, -n) * (1.0 - smooth(-z, -far, -e));
    let more = if z >= n {
        hermite(z, (D, 0.0, 0.0), (n, at_n.0, at_n.1))
    } else if z >= far {
        hermite(z, (n, at_n.0, at_n.1), (far, at_x.0, at_x.1))
    } else {
        // Through zero at E, with the value and the slope at X: the cubic
        // term is free, and left out.
        let (h, t) = (e - far, z - far);
        at_x.0 + at_x.1 * t - (at_x.0 + at_x.1 * h) * (t / h).powi(2)
    };
    (v + more, ring)
}

/// The cubic with a value and a slope at each of two places.
fn hermite(z: f64, (z0, v0, s0): (f64, f64, f64), (z1, v1, s1): (f64, f64, f64)) -> f64 {
    let h = z1 - z0;
    let t = (z - z0) / h;
    let (t2, t3) = (t * t, t * t * t);
    v0 * (2.0 * t3 - 3.0 * t2 + 1.0) + h * s0 * (t3 - 2.0 * t2 + t) + v1 * (3.0 * t2 - 2.0 * t3) + h * s1 * (t3 - t2)
}

/// Momentum theory, v = 1 / |flow|, and dv/dz: the state of a rotor that
/// works (`working`), or that of a windmill, whose inflow is the smaller.
fn momentum(z: f64, x: f64, working: bool) -> (f64, f64) {
    let start = if working { 1.0 + z.min(0.0).abs() } else { 1.0 / z.hypot(x) };
    // Newton's method on v^2 (x^2 + (z + v)^2) = 1.
    let v = (0..7).fold(start, |v, _| {
        let w = z + v;
        let square = x * x + w * w;
        let slope = 2.0 * v * (square + v * w);
        v - (v * v * square - 1.0) / slope.max(1e-3)
    });
    let w = z + v;
    let square = x * x + w * w;
    (v, -v * w / (square + v * w))
}

/// Both rotors and what turns them, ready to fly.
#[derive(Clone, Debug)]
pub struct Helicopter {
    pub description: Description,
    pub main: Disc,
    pub tail: Disc,
    /// Inertia of the rotors and their gears at the main rotor's speed.
    pub inertia: f64,
}

/// Everything one evaluation of the rotors gives.
#[derive(Clone, Copy, Debug, Default)]
pub struct Turning {
    /// Of both rotors about the centre of gravity, body axes. The main
    /// rotor's torque is in it.
    pub loads: Loads,
    pub main: Work,
    pub tail: Work,
    /// Where the pilot's hands and feet are.
    pub cyclic: DVec2,
    pub pedal: f64,
    /// Rate of change of `Rotors::tilt`, rad/s.
    pub tilt_rate: DVec2,
    pub coning: Heading<f64>,
    pub inflow: Heading<f64>,
    pub gradient: Heading<DVec2>,
    pub tail_inflow: Heading<f64>,
    /// Torque of the engine on its shaft, N m.
    pub engine_torque: f64,
    /// What the freewheel passes on, N m at the main rotor.
    pub driven: f64,
    /// Accelerations of the main rotor and the engine, rad/s^2, and how fast
    /// the grip turns, 1/s.
    pub acceleration: f64,
    pub engine_acceleration: f64,
    pub grip_rate: f64,
}

/// What the rotors meet at an instant.
pub struct Meets<'a> {
    pub air: &'a AirData,
    /// The airframe's angular velocity, body axes, rad/s.
    pub omega: DVec3,
    pub ground: Option<GroundPlane>,
    /// The engine's speed, rad/s, and its torque, N m, for an opening of the
    /// throttle.
    pub engine_speed: f64,
    pub engine: &'a dyn Fn(f64) -> f64,
    /// What damage leaves of the main and the tail rotor's work.
    pub left: [f64; 2],
}

/// The main rotor's wake, for what stands in it.
#[derive(Clone, Copy, Debug)]
pub struct Wake {
    hub: DVec3,
    up: DVec3,
    /// The way the wake goes, body axes, m/s.
    drift: DVec3,
    mean: f64,
    radius: f64,
}

impl Wake {
    /// The velocity the main rotor adds to the air at a point, m/s: the
    /// inflow at the disc and twice that far below, inside the skewed tube
    /// that the wake fills. Its edge is as wide as a third of the radius.
    pub fn at(&self, point: DVec3) -> DVec3 {
        let from = point - self.hub;
        let sinks = -self.drift.dot(self.up);
        let below = -from.dot(self.up);
        if below <= 0.0 || sinks < 0.5 {
            return DVec3::ZERO;
        }
        let axis = self.drift * (below / sinks);
        let off = (from - axis).length() / self.radius;
        let grown = 1.0 + below / below.hypot(self.radius);
        self.up * (-self.mean * grown * (1.0 - smooth(off, 0.7, 1.03)))
    }
}

impl Helicopter {
    pub fn new(d: &Description, section: &dyn Fn(&str) -> Result<Section, String>) -> Result<Helicopter, String> {
        let main = Disc::new(&d.main.blades, d.main.direction.signum(), section(&d.main.blades.section)?)?;
        let tail = Disc::new(&d.tail.blades, 1.0, section(&d.tail.blades.section)?)?;
        let inertia = main.blades * main.inertia + tail.blades * tail.inertia * d.tail.gear * d.tail.gear;
        Ok(Helicopter { description: d.clone(), main, tail, inertia })
    }

    /// The angular momentum of the main rotor at a speed, or its change at an
    /// acceleration, body axes. The tail rotor's and the engine's are small.
    pub(crate) fn momentum(&self, speed: f64) -> DVec3 {
        self.main.up * (self.main.direction * self.main.blades * self.main.inertia * speed)
    }

    /// The governed speed of the main rotor, rad/s.
    pub fn governed(&self) -> f64 {
        self.description.throttle.speed / self.description.transmission.gear
    }

    /// The carburettor's opening, with the grip and the collective where they
    /// are.
    pub fn opening(&self, grip: f64, collective: f64) -> f64 {
        (grip + self.correlated(collective)).clamp(0.0, 1.0)
    }

    /// What the collective alone opens it to.
    fn correlated(&self, collective: f64) -> f64 {
        let t = &self.description.throttle.correlator;
        let x = collective.clamp(0.0, 1.0);
        let i = t.windows(2).position(|w| x <= w[1][0]).unwrap_or(t.len() - 2);
        let k = (x - t[i][0]) / (t[i + 1][0] - t[i][0]);
        t[i][1] + k * (t[i + 1][1] - t[i][1])
    }

    /// The wake of the main rotor in state `r`.
    pub fn wake(&self, a: &AirData, omega: DVec3, r: &Rotors, left: f64) -> Wake {
        let mean = r.inflow.x * left;
        Wake {
            hub: self.main.hub,
            up: self.main.up,
            drift: a.flow(omega, self.main.hub) - self.main.up * mean,
            mean,
            radius: self.main.radius,
        }
    }

    /// Where the hands and feet are after `dt`: a control's rest is where its
    /// trim has it, and the input moves it from there toward its stops.
    fn hands(&self, r: &Rotors, c: &Controls, dt: f64) -> (DVec2, f64) {
        let asked = |trim: f64, input: f64| {
            let (from, input) = (trim.clamp(-1.0, 1.0), input.clamp(-1.0, 1.0));
            if input > 0.0 { from + input * (1.0 - from) } else { from + input * (1.0 + from) }
        };
        let most = dt / crate::controls::THROW_TIME;
        let towards = |now: f64, to: f64| now + (to - now).clamp(-most, most);
        // A pull is aft.
        let cyclic = DVec2::new(towards(r.cyclic.x, -asked(c.trim, c.pitch)), towards(r.cyclic.y, asked(c.roll_trim, c.roll)));
        (cyclic, towards(r.pedal, asked(c.yaw_trim, c.yaw)))
    }

    /// The rotors' loads in state `r` with what they meet, `at`, and the
    /// controls after `dt`.
    pub fn evaluate(&self, r: &Rotors, at: &Meets, c: &Controls, dt: f64) -> Turning {
        let (d, a, air) = (&self.description, at.air, &at.air.air);
        let Meets { omega, engine_speed, ground, left, .. } = *at;
        let (cyclic, pedal) = self.hands(r, c, dt);
        let between = |[low, high]: [f64; 2], x: f64| low + (high - low) * x;
        // The stops are not equally far from level.
        let stops = |[back, on]: [f64; 2], x: f64| 0.5 * (on - back) + 0.5 * (on + back) * x;

        // The main rotor.
        let m = &self.main;
        let flow = m.parts(a.flow(omega, m.hub));
        let turning = m.parts(omega);
        // A counterclockwise rotor turns about `up`.
        let direction = m.direction;
        let setting = Setting {
            speed: r.speed + direction * turning.z,
            pitch: between(d.main.collective, c.throttle.clamp(0.0, 1.0)),
            cyclic: DVec2::new(stops(d.main.fore, cyclic.x), stops(d.main.side, cyclic.y)),
            tilt: r.tilt,
            coning: r.coning,
            // A gust that is stronger on one side blows on that side.
            inflow: r.inflow - DVec3::new(0.0, m.up.dot(a.gradient * m.forward), m.up.dot(a.gradient * m.right)) * m.radius,
        };
        let main = m.work(air, flow, &setting).scaled(left[0]);
        let height = ground.map(|g| g.height + m.hub.dot(g.up));
        let inflow = m.mean(air.density, flow, r.inflow.x, main.force.z, height);
        let gradient = m.gradient(air.density, flow, r.inflow.x, &main);

        // The disc as a gyroscope. The air resists its turning in space:
        // `k` is a sixteenth of the Lock number.
        let flies = r.speed.max(FLIES);
        let k = self.lock(air.density) / 16.0;
        let (cos, sin) = (main.flapping.y / m.inertia / (2.0 * flies), main.flapping.z / m.inertia / (2.0 * flies));
        let whole = 1.0 + k * k;
        let space = DVec2::new((sin - k * cos) / whole, -(cos + k * sin) / whole);
        let tilt_rate = space - DVec2::new(turning.y, direction * turning.x);
        // The blade's weight has little to say.
        let coning = (main.flapping.x / m.inertia - 1.5 * crate::atmosphere::G0 / m.radius) / (flies * flies);

        // The tail rotor. The wake of the main rotor passes under it.
        let t = &self.tail;
        let tail_flow = t.parts(a.flow(omega, t.hub));
        let set = Setting {
            speed: r.speed * d.tail.gear,
            pitch: between(d.tail.pitch, 0.5 * (1.0 + pedal)),
            inflow: DVec3::new(r.tail_inflow, 0.0, 0.0),
            ..Setting::default()
        };
        let tail = t.work(air, tail_flow, &set).scaled(left[1]);
        let tail_inflow = t.mean(air.density, tail_flow, r.tail_inflow, tail.force.z, None);

        let on = |disc: &Disc, force: DVec3| {
            let force = disc.whole(force);
            Loads { force, moment: disc.hub.cross(force) }
        };
        // The air turns the rotor back, and the airframe with it.
        let twist = Loads { force: DVec3::ZERO, moment: m.up * (-direction * main.torque) };
        // A speed across it carries its stream away from the fin.
        let near = r.tail_inflow.abs() / r.tail_inflow.hypot(tail_flow.x.hypot(tail_flow.y)).max(1e-3);
        let pushes = tail.force * DVec3::new(1.0, 1.0, 1.0 - d.tail.fin * near);
        let loads = on(m, main.force) + on(t, pushes) + twist;

        // The drive.
        let x = &d.transmission;
        let governed = d.throttle.speed;
        let fan = x.accessories / governed * (engine_speed / governed).powi(2);
        // The key turns the starter while the engine does not run.
        let starter = if !c.cutoff && engine_speed < STARTS { STARTER * (1.0 - engine_speed / STARTS) } else { 0.0 };
        let engine_torque = (at.engine)(self.opening(r.grip, c.throttle)) + starter;
        let geared = tail.torque * d.tail.gear;
        let needed = main.torque + geared + x.loss * (main.torque.abs() + geared.abs());
        let step = dt.min(crate::dynamics::DT);
        let [rotor, engine_after, driven] = self.driven([r.speed, engine_speed], needed, engine_torque - fan, step);
        let engine_acceleration = (engine_after - engine_speed) / step;

        // The governor, with the engine near its speed.
        let g = &d.throttle;
        let error = (g.speed - engine_speed - g.ahead * engine_acceleration) / g.speed;
        let grip_rate = if let Some(at) = c.grip {
            ((at - r.grip) / dt).clamp(-TWIST, TWIST)
        } else if !c.governor_off && engine_speed > g.active * g.speed {
            // Its motor turns the grip no farther than the carburettor's stops.
            let open = self.correlated(c.throttle);
            (g.gain * error).clamp(-g.rate, g.rate).clamp((-open - r.grip) / dt, (1.0 - open - r.grip) / dt)
        } else {
            0.0
        };
        Turning {
            loads,
            main,
            tail,
            cyclic,
            pedal,
            tilt_rate,
            coning: Heading { target: coning.clamp(-0.1, d.main.stop + 0.1), rate: k * flies },
            inflow,
            gradient,
            tail_inflow,
            engine_torque,
            driven,
            acceleration: (rotor - r.speed) / step,
            engine_acceleration,
            grip_rate,
        }
    }

    /// The Lock number: the air's forces on a blade over its inertia's.
    pub fn lock(&self, density: f64) -> f64 {
        let m = &self.main;
        let outer = m.elements.iter().map(|e| e.chord * e.radius.powi(3) * e.width).sum::<f64>();
        // Over the whole blade the integral of r^3 is R^4 / 4.
        4.0 * density * m.slope * outer / m.inertia
    }

    /// The speeds of the rotor and the engine, rad/s, after `dt` with a torque
    /// against the one and that of the other, and what the freewheel passed
    /// on, N m at the rotor. It locks when the engine would overtake: the two
    /// then share their momentum, which is stable at any step.
    fn driven(&self, [rotor, engine]: [f64; 2], against: f64, torque: f64, dt: f64) -> [f64; 3] {
        let x = &self.description.transmission;
        let geared = x.inertia * x.gear * x.gear;
        let rotor = rotor - against / self.inertia * dt;
        let engine = (engine + torque / x.inertia * dt).max(0.0) / x.gear;
        let shared = ((engine - rotor) * self.inertia * geared / (self.inertia + geared)).max(0.0);
        [(rotor + shared / self.inertia).max(0.0), (engine - shared / geared) * x.gear, shared / dt]
    }

    /// The rotors after `dt`, given their evaluation in state `r`.
    pub(crate) fn after(&self, r: &Rotors, t: &Turning, dt: f64) -> Rotors {
        let speed = (r.speed + t.acceleration * dt).max(0.0);
        let grip = (r.grip + t.grip_rate * dt).clamp(-1.0, 1.0);
        self.turned(&Rotors { speed, grip, ..self.settled(r, t, dt) }, dt)
    }

    /// The rotors `dt` later at the speed that they have.
    pub fn turned(&self, r: &Rotors, dt: f64) -> Rotors {
        let on = |angle: f64, speed: f64| (angle + speed * dt).rem_euclid(TAU);
        Rotors { angle: [on(r.angle[0], r.speed), on(r.angle[1], r.speed * self.description.tail.gear)], ..*r }
    }

    /// How fast a hub that leans on the mast breaks it, 1/s: with its whole
    /// weight in a turn of the rotor or so at the governed speed, and slower
    /// with the square of the speed. An estimate. W. Johnson, "Helicopter
    /// Theory" (1980), section 9-6.
    pub(crate) fn bumps(&self, r: &Rotors) -> f64 {
        let stop = self.description.main.stop;
        let leans = ((r.tilt.length() / stop - 1.0) / (LEANS - 1.0)).clamp(0.0, 1.0);
        10.0 * leans * (r.speed / self.governed()).powi(2)
    }

    /// What the air moves, after `dt`: the disc and the inflow.
    pub(crate) fn settled(&self, r: &Rotors, t: &Turning, dt: f64) -> Rotors {
        let relax = |x: f64, to: f64, rate: f64| x + (to - x) * (1.0 - (-rate * dt).exp());
        let (mean, across) = (t.inflow, t.gradient);
        Rotors {
            tilt: (r.tilt + t.tilt_rate * dt).clamp_length_max(self.description.main.stop * LEANS),
            coning: relax(r.coning, t.coning.target, t.coning.rate),
            inflow: DVec3::new(
                relax(r.inflow.x, mean.target, mean.rate),
                relax(r.inflow.y, across.target.x, across.rate),
                relax(r.inflow.z, across.target.y, across.rate),
            ),
            tail_inflow: relax(r.tail_inflow, t.tail_inflow.target, t.tail_inflow.rate),
            cyclic: t.cyclic,
            pedal: t.pedal,
            ..*r
        }
    }
}

impl Work {
    fn scaled(self, share: f64) -> Work {
        Work { force: self.force * share, torque: self.torque * share, flapping: self.flapping * share, ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Momentum theory against a search in small steps for v (x^2 + (z + v)^2)^1/2 = 1.
    #[test]
    fn momentum_theory_is_solved() {
        for (z, x) in [(0.0f64, 0.0f64), (1.0, 0.0), (3.0, 0.5), (0.5, 2.0), (0.0, 4.0), (-1.0, 1.5), (-3.0, 1.0)] {
            let left = |v: f64| v * x.hypot(z + v) - 1.0;
            // The first root is that of a rotor that works, or of a windmill.
            let brute = (0..400_000).map(|i| i as f64 * 1e-5).find(|&v| left(v) >= 0.0).unwrap();
            let (v, slope) = momentum(z, x, z > -1.8);
            assert!((v - brute).abs() < 2e-5, "climb {z}, across {x}: {v}, not {brute}");
            let near = |z: f64| momentum(z, x, z > -1.8).0;
            assert!((slope - (near(z + 1e-4) - near(z - 1e-4)) / 2e-4).abs() < 1e-4, "climb {z}, across {x}");
        }
    }

    /// W. Johnson, NASA TP-2005-213477: a steady descent becomes unstable at
    /// 0.45 and stable again at 1.5 of the hover's induced velocity (table 4,
    /// N and X), and the instability ends at a speed across of 0.95.
    #[test]
    fn a_vortex_ring_is_where_johnson_has_it() {
        // The flow through the disc falls with the climb, or grows: unstable.
        let unstable = |z: f64, x: f64| {
            let through = |z: f64| z + induced_velocity(z, x).0;
            through(z + 5e-4) < through(z - 5e-4) - 1e-9
        };
        let edges: Vec<f64> = (1..2500).map(|i| -1e-3 * i as f64).filter(|&z| unstable(z, 0.0) != unstable(z - 1e-3, 0.0)).collect();
        assert_eq!(edges.len(), 2, "{edges:?}");
        assert!((edges[0] + 0.45).abs() < 0.01 && (edges[1] + 1.5).abs() < 0.01, "{edges:?}");
        assert!((-0.45 + induced_velocity(-0.45, 0.0).0 - 0.85).abs() < 1e-6);
        assert!((-1.5 + induced_velocity(-1.5, 0.0).0 - 1.25).abs() < 1e-6);
        assert!((1..2500).all(|i| !unstable(-1e-3 * i as f64, 0.96)));
        // It has no jumps.
        for x in [0.0, 0.3, 0.6, 0.9, 1.0] {
            for i in 0..3000 {
                let at = |i: i32| induced_velocity(-1e-3 * f64::from(i), x).0;
                assert!((at(i + 1) - at(i)).abs() < 0.03, "climb {}, across {x}", -1e-3 * f64::from(i));
            }
        }
    }
}
