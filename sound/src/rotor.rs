//! A helicopter's rotors, the main one and the tail one.
//!
//! - **The tones** at the blade passing and its harmonics (`near::pass`): the
//!   forces of the blades, and the air that their thickness pushes aside,
//!   worked out over a turn for a rotor that flies in any direction. The
//!   thrust of a blade is not the same all round: it varies at every multiple
//!   of the speed (`Blades::unsteady`), by less for the higher ones
//!   (`FALL`). That variation makes most of what is heard of the tail rotor,
//!   which cuts through the wake of the main one.
//! - **The slap**: a blade that meets the vortex from the tip of the one
//!   ahead of it takes a sudden blow. How near it comes depends on the air
//!   through the disc, which carries the vortices down: there is little of it
//!   in a shallow descent, and in a climb the vortices are gone.
//! - **The broadband noise** by Schlegel, King and Mull as the propeller's
//!   (`model::vortex`), which was measured on helicopters' rotors. It comes
//!   in blows at the blade passing (`blows`), which carry the beat of the
//!   rotor in a loudspeaker that plays nothing of its low tones.
//!
//! The variation of the thrust, the size of the slap and the level of the
//! noise are fitted to recordings (assets/aircraft/r22/recordings.toml).

use crate::model::{Band, Inputs, Tone, vortex};
use crate::near::{Rotor, Source, pass, sources};

/// The main rotor and the tail rotor.
pub const ROTORS: usize = 2;
/// Harmonics of the blade passing synthesised.
pub const HARMONICS: usize = 40;

/// The blades of a rotor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Blades {
    /// 0 for no rotor.
    pub count: u32,
    /// Tip radius, m, the root over it, and the chord, m, and the thickness
    /// over the chord at 0.7 of it.
    pub radius: f64,
    pub root: f64,
    pub chord: f64,
    pub thickness: f64,
    /// From where the listener is measured, body axes, m; and the way the
    /// thrust goes, a unit vector.
    pub hub: [f64; 3],
    pub axis: [f64; 3],
    /// 1 turning right-handed about that axis, -1 the other way.
    pub direction: f64,
    /// How far the thrust of a blade varies at the first multiples of the
    /// speed, over its mean.
    pub unsteady: f64,
    /// The blow of a vortex that a blade meets head on, over its thrust.
    pub slap: f64,
    /// The broadband noise over the method's, dB.
    pub noise: f64,
    /// How much of its pressure comes into the cabin past the panels, through
    /// the gaps of the doors and the vents.
    pub inside: f64,
}

pub const BLADES_WORDS: usize = 16;

impl Blades {
    pub fn words(&self) -> [f64; BLADES_WORDS] {
        let ([hx, hy, hz], [ax, ay, az]) = (self.hub, self.axis);
        [f64::from(self.count), self.radius, self.root, self.chord, self.thickness, hx, hy, hz, ax, ay, az, self.direction, self.unsteady, self.slap, self.noise, self.inside]
    }

    pub fn from_words(w: &[f64]) -> Blades {
        Blades {
            count: w[0] as u32,
            radius: w[1],
            root: w[2],
            chord: w[3],
            thickness: w[4],
            hub: [w[5], w[6], w[7]],
            axis: [w[8], w[9], w[10]],
            direction: w[11],
            unsteady: w[12],
            slap: w[13],
            noise: w[14],
            inside: w[15],
        }
    }
}

/// How a rotor turns at an instant.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spin {
    /// rad/s, N and N m.
    pub speed: f64,
    pub thrust: f64,
    pub torque: f64,
    /// The air's speed through the disc against the thrust, m/s.
    pub through: f64,
}

pub const SPIN_WORDS: usize = 4;

impl Spin {
    pub fn words(&self) -> [f64; SPIN_WORDS] {
        [self.speed, self.thrust, self.torque, self.through]
    }

    pub fn from_words(w: &[f64]) -> Spin {
        Spin { speed: w[0], thrust: w[1], torque: w[2], through: w[3] }
    }
}

/// What is heard of a rotor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beat {
    /// The blade passing as heard, Hz, and its harmonics.
    pub passing: f64,
    pub harmonics: [Tone; HARMONICS],
    pub hiss: Band,
    /// The hiss's pressure over its rms, evenly through a blade passing.
    pub blows: [f64; BLOWS],
    /// `Blades::inside` for one who sits in the cabin.
    pub inside: f64,
}

impl Default for Beat {
    fn default() -> Beat {
        Beat { passing: 0.0, harmonics: [Tone::default(); HARMONICS], hiss: Band::default(), blows: [1.0; BLOWS], inside: 0.0 }
    }
}

/// How much further up a helicopter's hiss goes than a propeller's, whose law
/// it has: as in wptFW3bqZfc.
const BRIGHT: f64 = 1.8;

/// The points of a passing at which the hiss's level is worked out.
pub const BLOWS: usize = 48;
/// Where on a blade most of its hiss is made, over the radius: an estimate.
const HISSES: f64 = 0.85;
/// The power of a source that comes on with a Mach number M goes as (1 - M) to
/// this: -4 of a force in motion (M. J. Lighthill, "On sound generated
/// aerodynamically", 1952), and -1.7 as its spectrum, which falls 5 dB an
/// octave (`model::vortex`), is heard so much higher.
const COMING: f64 = -5.7;
/// The least of the power that a blade radiates to where it comes from, over
/// that to where it goes: an estimate.
const ASTERN: f64 = 0.02;

/// The variation of the thrust falls with the multiple of the speed to this
/// power. An estimate: with it the harmonics of the R22's tail rotor fall as
/// in recordings.
const FALL: f64 = 1.5;

/// The points round a turn at which the pressure is worked out. The slap is
/// some four of them long.
const POINTS: usize = 192;

/// How long after its birth a vortex meets the next blade, in blade passings,
/// and how near the blade must come, m, for half of the blow: about the size
/// of its core and of its wandering. Estimates.
const MEETS: f64 = 1.5;
const NEAR: f64 = 0.3;
/// Where the blade meets it, on the side where it comes on, and over how much
/// of the turn, rad. Estimates.
const WHERE: f64 = 1.1;
const BLOW: f64 = 0.06;
/// The speed of the flight over the tips' at which the vortices are left in
/// the way of the blades: an estimate. In the hover they go straight down.
const LEFT_BEHIND: f64 = 0.06;

/// How much of the slap a rotor makes, 0 to 1.
fn meeting(b: &Blades, spin: &Spin, along: f64) -> f64 {
    let passing = std::f64::consts::TAU / (f64::from(b.count) * spin.speed);
    let apart = spin.through * MEETS * passing;
    let advance = along / (spin.speed * b.radius);
    let across = (advance / LEFT_BEHIND).powi(2);
    across / (1.0 + across) / (1.0 + (apart / NEAR).powi(2))
}

/// A blade's thrust over its mean at the points of a turn, and its change with
/// the angle.
fn loads(b: &Blades, slap: f64) -> [[f64; 2]; POINTS] {
    let mut out = [[1.0, 0.0]; POINTS];
    let step = std::f64::consts::TAU / POINTS as f64;
    if b.unsteady > 0.0 {
        for k in 1..POINTS / 2 {
            let n = k as f64;
            // Phases that do not all peak at once.
            let ((mut s, mut c), (s1, c1)) = ((n * n).sin_cos(), (n * step).sin_cos());
            let size = b.unsteady * n.powf(-FALL);
            for [now, change] in &mut out {
                *now += size * c;
                *change -= size * n * s;
                (c, s) = (c * c1 - s * s1, s * c1 + c * s1);
            }
        }
    }
    if slap > 0.0 {
        for (i, [now, change]) in out.iter_mut().enumerate() {
            let x = (i as f64 * step - WHERE) / BLOW;
            let bump = slap * (-0.5 * x * x).exp();
            // Up and down: the vortex blows down on one side and up on the other.
            *now -= bump * x;
            *change -= bump * (1.0 - x * x) / BLOW;
        }
    }
    out
}

/// How the harmonics of the wake's blows on the cabin fall: an estimate, as in
/// the recording of an R22's cabin in the hover (M6r2RRsblQA, 20 to 28 s), whose
/// second one is as loud as the engine's firing.
pub(crate) const WASHES: f64 = -0.6;

/// The thrust over the disc's area, Pa, as far as the wake goes down on the
/// cabin: as the induced velocity over the hover's, by Glauert's momentum
/// theory for a disc that goes through the air level.
pub(crate) fn wash(b: &Blades, spin: &Spin, s: &Inputs) -> f64 {
    if b.count == 0 || spin.thrust <= 0.0 {
        return 0.0;
    }
    let pressure = spin.thrust / (std::f64::consts::PI * b.radius * b.radius);
    let hover = pressure / (2.0 * s.density);
    let half = 0.5 * dot(s.velocity, s.velocity) / hover;
    pressure * (half.hypot(1.0) - half).sqrt()
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// A rotor as heard.
pub fn heard(b: &Blades, spin: &Spin, s: &Inputs) -> Beat {
    let c = s.speed_of_sound.max(1.0);
    if b.count == 0 || spin.speed * b.radius / c < 1e-2 {
        return Beat::default();
    }
    let to: [f64; 3] = std::array::from_fn(|i| s.listener[i] - b.hub[i]);
    let distance = dot(to, to).sqrt().max(0.3);
    // Where the listener was from the place that the sound left: `near`.
    let speed = dot(s.velocity, s.velocity).sqrt();
    let u = s.velocity.map(|v| v * (0.9 * c / speed.max(1e-9)).min(1.0));
    let (tu, uu) = (dot(to, u), dot(u, u));
    let delay = (tu + (tu * tu + (c * c - uu) * distance * distance).sqrt()) / (c * c - uu);
    let way: [f64; 3] = std::array::from_fn(|i| (to[i] + u[i] * delay) / (c * delay));
    let moving = 1.0 - dot(u, way) / c;
    let doppler = (moving - dot(s.listener_velocity, way) / c) / moving;

    // A blade starts at the tail, or for a tail rotor at the top.
    let start = if b.axis[2].abs() > 0.7 { [-1.0, 0.0, 0.0] } else { [0.0, 0.0, -1.0] };
    let off = dot(start, b.axis);
    let e1: [f64; 3] = std::array::from_fn(|i| start[i] - off * b.axis[i]);
    let e1 = e1.map(|x| x / dot(e1, e1).sqrt());
    let e2 = cross(b.axis, e1).map(|x| x * b.direction.signum());
    let rotor = Rotor {
        blades: b.count,
        radius: b.radius,
        speed: spin.speed,
        thrust: spin.thrust,
        torque: spin.torque,
        axis: b.axis,
        e1,
        e2,
        velocity: u,
        speed_of_sound: c,
    };
    let across = (uu - dot(u, b.axis).powi(2)).max(0.0).sqrt();
    let loads = loads(b, b.slap * meeting(b, spin, across));
    let load = |angle: f64| {
        let at = angle.rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU * POINTS as f64;
        let (n, part) = (at as usize % POINTS, at.fract());
        let (a, b) = (loads[n], loads[(n + 1) % POINTS]);
        [a[0] + part * (b[0] - a[0]), a[1] + part * (b[1] - a[1])]
    };
    // The section's area, that of the symmetrical four-digit ones: 0.685 of
    // its thickness times its chord.
    let forces: [Source; 4] = sources(b.root);
    let mass = s.density * 0.685 * b.thickness * b.chord * b.chord * b.radius * (1.0 - b.root) / forces.len() as f64;
    let mut out = [(0.0, 0.0); HARMONICS];
    pass(&rotor, &forces, load, mass, POINTS, [to[0], to[1], to[2]], &mut out);
    let tip = spin.speed * b.radius;
    let mut beat = Beat { passing: f64::from(b.count) * spin.speed / std::f64::consts::TAU * doppler, ..Beat::default() };
    for (i, (tone, (cos, sin))) in beat.harmonics.iter_mut().zip(out).enumerate() {
        // The chord is not a point: RP-1258, eq. (18), at 0.8 of the radius.
        let x = (i + 1) as f64 * f64::from(b.count) * spin.speed * b.chord / (2.0 * 0.8 * tip);
        let k = (x.sin() / x).abs();
        *tone = Tone { cos: cos * k, sin: sin * k };
    }

    let v07 = 0.7 * tip;
    let area = f64::from(b.count) * b.chord * b.radius * (1.0 - b.root);
    let hiss = vortex(area, v07, spin.thrust, [b.chord, b.thickness], s.density, distance, doppler);
    beat.hiss = Band { end: BRIGHT * hiss.end, rms: hiss.rms * 10f64.powf(b.noise / 20.0), ..hiss };
    beat.blows = blows(&rotor, to);
    beat
}

/// The hiss's pressure over its rms through a blade passing as it is heard at
/// `to` from the hub, in time with `near::pass`: blade 0 at e1 at its start.
///
/// The noise leaves a blade at its trailing edge, which radiates it ahead of the
/// blade and hardly behind it: as sin^2 of half the angle from downstream
/// (T. F. Brooks, D. S. Pope and M. A. Marcolini, "Airfoil Self-Noise and
/// Prediction", NASA RP-1218, 1989, eq. (B1)). So a listener level with the
/// disc hears each blade as it comes on, and one under it no blows.
fn blows(rotor: &Rotor, to: [f64; 3]) -> [f64; BLOWS] {
    let (c, omega, n) = (rotor.speed_of_sound, rotor.speed, rotor.blades);
    let radius = HISSES * rotor.radius;
    let mut power = [0.0; BLOWS];
    for blade in 0..n {
        let mut delay = dot(to, to).sqrt() / c;
        for (i, power) in power.iter_mut().enumerate() {
            let heard = std::f64::consts::TAU * (i as f64 / BLOWS as f64 + f64::from(blade)) / f64::from(n);
            let (mut level, mut left) = (0.0, f64::MAX);
            // How long the sound was on its way, by Newton's method.
            for _ in 0..12 {
                let (sin, cos) = (heard - omega * delay).sin_cos();
                let from: [f64; 3] = std::array::from_fn(|k| radius * (rotor.e1[k] * cos + rotor.e2[k] * sin));
                let moves: [f64; 3] = std::array::from_fn(|k| rotor.velocity[k] + omega * radius * (rotor.e2[k] * cos - rotor.e1[k] * sin));
                let way: [f64; 3] = std::array::from_fn(|k| to[k] + rotor.velocity[k] * delay - from[k]);
                let distance = dot(way, way).sqrt();
                let coming = dot(way, moves) / distance;
                let ahead = 0.5 * (1.0 + coming / dot(moves, moves).sqrt());
                let one = (1.0 - coming / c).max(0.05);
                level = (ahead + ASTERN) * one.powf(COMING) / (distance * distance);
                if left < 1e-6 {
                    break;
                }
                let step = (delay - distance / c) / one;
                delay -= step;
                left = step.abs();
            }
            *power += level;
        }
    }
    let mean = power.iter().sum::<f64>() / BLOWS as f64;
    power.map(|p| (p / mean).sqrt())
}

/// The hiss's pressure over its rms at `phase` of a passing.
pub(crate) fn blow(beat: &Beat, phase: f64) -> f64 {
    let at = phase * BLOWS as f64;
    let (i, part) = (at as usize % BLOWS, at.fract());
    beat.blows[i] + part * (beat.blows[(i + 1) % BLOWS] - beat.blows[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Level with the disc of an R22 a recording's noise rises 15 dB and more
    /// twice a turn (wptFW3bqZfc, 2 to 18 s); under it there are no blows.
    #[test]
    fn the_blades_are_heard_as_they_come_on() {
        let rotor = Rotor { blades: 2, radius: 3.84, speed: 55.5, thrust: 6000.0, torque: 900.0, axis: [0.0, 0.0, -1.0], e1: [-1.0, 0.0, 0.0], e2: [0.0, -1.0, 0.0], velocity: [0.0; 3], speed_of_sound: 340.0 };
        let range = |to| {
            let b = blows(&rotor, to);
            let (least, most) = b.iter().fold((f64::MAX, 0.0f64), |(a, z), x| (a.min(*x), z.max(*x)));
            20.0 * (most / least).log10()
        };
        let (beside, under) = (range([0.0, 40.0, 3.0]), range([0.0, 0.1, 60.0]));
        assert!((15.0..30.0).contains(&beside) && under < 0.5, "{beside:.1} dB beside it, {under:.1} under it");
    }
}
