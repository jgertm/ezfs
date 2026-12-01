//! The propeller's steady loading heard anywhere, near or far: the
//! loading term of Farassat's Formulation 1A, eq. (68) of Farassat,
//! "Derivation of Formulations 1 and 1A of Farassat", NASA/TM-2007-214853
//! (2007), the exact solution of the Ffowcs Williams–Hawkings equation
//! for forces on surfaces moving below the speed of sound, near-field
//! terms (1/r^2) included:
//!
//! 4 pi p_L = [ l'_r / (c r (1 - M_r)^2) + (r^ . M') l_r / (c r (1 - M_r)^3) ]_ret
//!          + [ (l_r - l . M) / (r^2 (1 - M_r)^2) + (M_r - M^2) l_r / (r^2 (1 - M_r)^3) ]_ret
//!
//! with l the force on the air, ' a derivative in the source's time, r^
//! the unit vector from the source at its retarded time to the observer.
//! The blades are compact in chord: each is a few point forces along its
//! span, carrying the thrust and the torque in an estimated radial
//! distribution (`SOURCES`). The pressure is worked out over one
//! blade-passing period at the listener, who rides with the aircraft,
//! and its harmonics taken from it. Far from the propeller it is Gutin's
//! and Hanson's eq. (20), which a test holds it to; near it, on the
//! canopy a metre or two behind the disc, it is the blades' near field,
//! which the far-field formulas leave out.


/// A point force on a blade: its radius over the tip radius, and its
/// shares of the thrust and of the torque.
#[derive(Clone, Copy, Debug)]
pub struct Source {
    pub z: f64,
    pub thrust: f64,
    pub torque: f64,
}

/// Point forces along a blade from `root` (radius over tip radius) to the
/// tip, at the midpoints of four equal parts, carrying the thrust as
/// z^2 sqrt(1 - z) and the torque as z^3 sqrt(1 - z): an estimate of the
/// shape of a propeller's loading, rising outward and falling to nothing
/// at the tip as a Goldstein loading does.
pub fn sources(root: f64) -> [Source; 4] {
    let width = (1.0 - root) / 4.0;
    let mut out = [Source { z: 0.0, thrust: 0.0, torque: 0.0 }; 4];
    let (mut t, mut q) = (0.0, 0.0);
    for (i, s) in out.iter_mut().enumerate() {
        let z = root + width * (i as f64 + 0.5);
        let shape = z * z * (1.0 - z).sqrt();
        *s = Source { z, thrust: shape, torque: shape * z };
        t += shape;
        q += shape * z;
    }
    for s in &mut out {
        s.thrust /= t;
        s.torque /= q;
    }
    out
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// What the loading needs to know.
pub struct Rotor {
    pub blades: u32,
    pub radius: f64,
    /// rad/s.
    pub speed: f64,
    pub thrust: f64,
    pub torque: f64,
    /// The shaft forward, and the disc's axes: e1, and e2 a quarter turn
    /// on in the sense of rotation.
    pub axis: [f64; 3],
    pub e1: [f64; 3],
    pub e2: [f64; 3],
    /// The aircraft's velocity through the air, m/s.
    pub velocity: [f64; 3],
    pub speed_of_sound: f64,
}

/// Samples of one blade's pressure over a revolution, per blade: enough
/// for the propeller's 16 harmonics of the blade-passing frequency, which
/// are the blade's harmonics m B of the shaft's.
const SAMPLES_PER_BLADE: usize = 36;
const MOST_SAMPLES: usize = 36 * 8;

/// Harmonic m's complex amplitude, Pa, as p(t) = Re{P exp(-i m B Omega t)}
/// at the listener (`listener` from the hub, moving at `listener_velocity`
/// relative to the aircraft), blade 0 at e1 at time 0; for m = 1 to
/// `out.len()`. The blades are alike and evenly spaced, so the
/// propeller's harmonic m is B times blade 0's harmonic m B of the
/// shaft's speed: one blade is worked out, over one revolution.
pub fn harmonics(rotor: &Rotor, forces: &[Source], listener: [f64; 3], listener_velocity: [f64; 3], out: &mut [(f64, f64)]) {
    let c = rotor.speed_of_sound;
    let omega = rotor.speed;
    let b = rotor.blades as usize;
    let samples = (SAMPLES_PER_BLADE * b).min(MOST_SAMPLES);
    let revolution = std::f64::consts::TAU / omega;
    let dt = revolution / samples as f64;
    let u = rotor.velocity;
    let observer_velocity = [u[0] + listener_velocity[0], u[1] + listener_velocity[1], u[2] + listener_velocity[2]];
    let mut p = [0.0f64; MOST_SAMPLES];
    for f in forces {
        let rho = f.z * rotor.radius;
        let thrust = rotor.thrust * f.thrust / b as f64;
        let tangential = rotor.torque * f.torque / (b as f64 * rho.max(1e-9));
        let at = |tau: f64| {
            let (sn, cs) = (omega * tau).sin_cos();
            let radial = [rotor.e1[0] * cs + rotor.e2[0] * sn, rotor.e1[1] * cs + rotor.e2[1] * sn, rotor.e1[2] * cs + rotor.e2[2] * sn];
            let path = [-rotor.e1[0] * sn + rotor.e2[0] * cs, -rotor.e1[1] * sn + rotor.e2[1] * cs, -rotor.e1[2] * sn + rotor.e2[2] * cs];
            let y = [u[0] * tau + rho * radial[0], u[1] * tau + rho * radial[1], u[2] * tau + rho * radial[2]];
            (y, radial, path)
        };
        let mut tau = f64::NAN;
        for (n, sample) in p[..samples].iter_mut().enumerate() {
            let t = dt * n as f64;
            let x = [
                listener[0] + observer_velocity[0] * t,
                listener[1] + observer_velocity[1] * t,
                listener[2] + observer_velocity[2] * t,
            ];
            // The retarded time, tau = t - r / c, by Newton's method from
            // the last sample's.
            if tau.is_nan() {
                // The hub's retarded time, exactly, for a start: with
                // a = x(t) - U t and D = t - tau, |a + U D| = c D, a
                // quadratic in D with one positive root below Mach 1. The
                // blade is then within its radius of it.
                let a = [x[0] - u[0] * t, x[1] - u[1] * t, x[2] - u[2] * t];
                let (au, uu, aa) = (dot(a, u), dot(u, u), dot(a, a));
                let delay = (au + (au * au + (c * c - uu) * aa).sqrt()) / (c * c - uu);
                tau = t - delay;
            } else {
                tau += dt;
            }
            let mut state = at(tau);
            for _ in 0..12 {
                let (y, _, path) = state;
                let d = [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
                let r = dot(d, d).sqrt();
                let v = [u[0] + rho * omega * path[0], u[1] + rho * omega * path[1], u[2] + rho * omega * path[2]];
                let mr = dot(d, v) / (r * c);
                let step = (tau - t + r / c) / (1.0 - mr);
                tau -= step;
                state = at(tau);
                if step.abs() < 1e-9 * dt {
                    break;
                }
            }
            let (y, radial, path) = state;
            let d = [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
            let r = dot(d, d).sqrt();
            let hat = [d[0] / r, d[1] / r, d[2] / r];
            let mach = [
                (u[0] + rho * omega * path[0]) / c,
                (u[1] + rho * omega * path[1]) / c,
                (u[2] + rho * omega * path[2]) / c,
            ];
            let mach_dot = [-rho * omega * omega * radial[0] / c, -rho * omega * omega * radial[1] / c, -rho * omega * omega * radial[2] / c];
            // The force on the air: the thrust's reaction aft, and the blade
            // pushing the air along its path; its rate as the path turns.
            let l = [
                -thrust * rotor.axis[0] + tangential * path[0],
                -thrust * rotor.axis[1] + tangential * path[1],
                -thrust * rotor.axis[2] + tangential * path[2],
            ];
            let l_dot = [-tangential * omega * radial[0], -tangential * omega * radial[1], -tangential * omega * radial[2]];
            let mr = dot(hat, mach);
            let one = 1.0 - mr;
            let lr = dot(l, hat);
            let m2 = dot(mach, mach);
            *sample += (dot(l_dot, hat) / (c * r * one * one)
                + dot(hat, mach_dot) * lr / (c * r * one * one * one)
                + (lr - dot(l, mach)) / (r * r * one * one)
                + (mr - m2) * lr / (r * r * one * one * one))
                / (4.0 * std::f64::consts::PI);
        }
    }
    for (i, o) in out.iter_mut().enumerate() {
        let order = ((i + 1) * b) as f64;
        let (mut a, mut bb) = (0.0, 0.0);
        // cos and sin of the order's angle at each sample, by rotation.
        let (s1, c1) = (std::f64::consts::TAU * order / samples as f64).sin_cos();
        let (mut cs, mut sn) = (1.0, 0.0);
        for v in &p[..samples] {
            a += v * cs;
            bb += v * sn;
            (cs, sn) = (cs * c1 - sn * s1, sn * c1 + cs * s1);
        }
        // B blades, each's harmonic: B times blade 0's.
        *o = (2.0 * b as f64 * a / samples as f64, 2.0 * b as f64 * bb / samples as f64);
    }
}
