//! Turbulence: the air's velocity about the mean wind, as a field.
//!
//! The field is a sum of plane waves of velocity across their own
//! direction, so the air neither gathers nor thins out (kinematic
//! simulation: Fung, Hunt, Malik and Perkins, "Kinematic simulation of
//! homogeneous turbulence by unsteady random Fourier modes", Journal of
//! Fluid Mechanics 236, 281, 1992). Their energies follow von Kármán's
//! spectrum, the one MIL-F-8785C (1980, section 3.7) flies aircraft
//! through. Each wave is a pure function of the world's seed, the place
//! and the time. It goes with the wind, and lives as long as an eddy of
//! its size turns over: the same place and time have the same gust,
//! whoever asks.
//!
//! `Scale` is how strong the turbulence is and how large its eddies are;
//! `convection` and `wind` say what it is at a place. `mil` has the
//! levels a pilot can ask for, from the same specification.
//!
//! The velocity comes with its gradient: a gust that differs from wingtip
//! to wingtip rolls the aircraft, and from nose to tail pitches and yaws
//! it. Eddies smaller than the aircraft average out over it. The
//! gradient's filter makes its rolling gusts those of the specification.

use std::f64::consts::{PI, TAU};
use std::sync::LazyLock;

use glam::{DMat3, DQuat, DVec3};
use noise::{TURBULENCE, xxh32};

/// Waves in three directions at right angles, in each of three bands an
/// octave, from 16 km to 8 m long.
const BANDS: usize = 34;
const BANDS_PER_OCTAVE: f64 = 3.0;
const LONGEST: f64 = 16_384.0;
const WAVES: usize = 3 * BANDS;

/// How fast an eddy hands its energy on, m²/s³, for how long it lives:
/// about what light to moderate turbulence dissipates.
const DISSIPATION: f64 = 1e-3;

/// Von Kármán's a: the spectrum's scale of length to L.
const A: f64 = 1.339;

/// The waves: an array for each number, for the loops to run over.
struct Waves {
    /// The wave number, cycles/m, ECEF.
    k: [[f64; WAVES]; 3],
    /// The velocity's cosine and sine parts, of unit variance a band.
    cosine: [[f64; WAVES]; 3],
    sine: [[f64; WAVES]; 3],
    /// Its phase, and how much further it is a life later, cycles.
    phase: [f64; WAVES],
    step: [f64; WAVES],
    /// How often it lives, 1/s, and where in a life it is at time 0.
    rate: [f64; WAVES],
    life: [f64; WAVES],
    /// log2 of 1.339 times each band's wave number, rad/m, and the number.
    log: [f64; BANDS],
    number: [f64; BANDS],
}

/// A rotation, all as likely, from three numbers from 0 up to 1: Shoemake,
/// "Uniform random rotations", Graphics Gems III (1992).
fn turned([u, a, b]: [f64; 3]) -> DMat3 {
    let ((s1, c1), (s2, c2)) = ((TAU * a).sin_cos(), (TAU * b).sin_cos());
    let (p, q) = ((1.0 - u).sqrt(), u.sqrt());
    DMat3::from_quat(DQuat::from_xyzw(p * s1, p * c1, q * s2, q * c2))
}

static FIELD: LazyLock<Waves> = LazyLock::new(|| {
    let key = TURBULENCE.key().0;
    // A number from 0 up to 1.
    let unit = |band: usize, n: u32| xxh32(key, &[band as u32, n]) as f64 / 4_294_967_296.0;
    let mut w = Waves {
        k: [[0.0; WAVES]; 3],
        cosine: [[0.0; WAVES]; 3],
        sine: [[0.0; WAVES]; 3],
        phase: [0.0; WAVES],
        step: [0.0; WAVES],
        rate: [0.0; WAVES],
        life: [0.0; WAVES],
        log: [0.0; BANDS],
        number: [0.0; BANDS],
    };
    for band in 0..BANDS {
        let length = LONGEST * (-(band as f64) / BANDS_PER_OCTAVE).exp2();
        w.number[band] = TAU / length;
        w.log[band] = (A * w.number[band]).log2();
        let turn = turned([0, 1, 2].map(|n| unit(band, n)));
        for j in 0..3 {
            let (i, of) = (3 * band + j, |n: u32| unit(band, 8 * (j as u32 + 1) + n));
            let stretch = ((of(0) - 0.5) / BANDS_PER_OCTAVE).exp2();
            let k = turn.col(j) * stretch / length;
            let (e1, e2) = (turn.col((j + 1) % 3), turn.col((j + 2) % 3));
            let ((s1, c1), (s2, c2)) = ((TAU * of(1)).sin_cos(), (TAU * of(2)).sin_cos());
            let (cosine, sine) = (e1 * c1 + e2 * c2, -(e1 * s1 + e2 * s2));
            for axis in 0..3 {
                w.k[axis][i] = k[axis];
                w.cosine[axis][i] = cosine[axis];
                w.sine[axis][i] = sine[axis];
            }
            w.phase[i] = of(3);
            w.step[i] = of(4);
            // An eddy turns over in (λ²/ε)^(1/3).
            w.rate[i] = (DISSIPATION / (length * length)).cbrt();
            w.life[i] = of(5);
        }
    }
    w
});

/// The share of von Kármán's energy in a band, against log2 of 1.339 L k,
/// eight entries a band.
const ENTRIES: usize = 8;
const LEAST: f64 = -12.0;
const SHARES: usize = 30 * 3 * ENTRIES;

static SHARE: LazyLock<Vec<f64>> = LazyLock::new(|| {
    // E(k) goes as x⁴/(1+x²)^(17/6) with x = 1.339 L k; over a step of
    // log x, as x times that.
    let step = 1.0 / (BANDS_PER_OCTAVE * ENTRIES as f64);
    let density = |t: f64| {
        let x = t.exp2();
        x.powi(5) / (1.0 + x * x).powf(17.0 / 6.0)
    };
    let fine: Vec<f64> = (0..SHARES + ENTRIES).map(|i| density(LEAST + (i as f64 + 0.5 - ENTRIES as f64 / 2.0) * step)).collect();
    // Past the table's end the energy falls as k^(-5/3).
    let rest = fine[fine.len() - 1] / (1.0 - (-2.0 / 3.0 * step).exp2());
    let whole: f64 = fine.iter().sum::<f64>() + rest;
    fine.windows(ENTRIES).map(|w| w.iter().sum::<f64>() / whole).collect()
});

/// Turbulence as von Kármán's spectrum has it: the standard deviation,
/// m/s, and the length, m, of the horizontal components and of the
/// vertical one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scale {
    pub level: f64,
    pub level_length: f64,
    pub vertical: f64,
    pub vertical_length: f64,
}

/// What the air at a place does besides the mean wind, in the axes the
/// place is given in: its velocity, m/s, and how that changes from place
/// to place, 1/s: the gradient's columns are the derivatives along x, y, z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gust {
    pub velocity: DVec3,
    pub gradient: DMat3,
}

impl Gust {
    pub const NONE: Gust = Gust { velocity: DVec3::ZERO, gradient: DMat3::ZERO };
}

/// Weaker turbulence than this is none, m/s.
const NEGLIGIBLE: f64 = 1e-3;

/// `x` less the nearest whole number. The sum rounds to it: the numbers
/// about 1.5 · 2^52 are whole.
#[inline(always)]
fn wrapped(x: f64) -> f64 {
    const WHOLE: f64 = 6_755_399_441_055_744.0;
    x - ((x + WHOLE) - WHOLE)
}

/// The sine of `x` cycles, for `x` from -1/4 to 1/4: Taylor's series, to
/// 6e-8.
#[inline(always)]
fn sine(x: f64) -> f64 {
    let a = TAU * x;
    let s = a * a;
    a * (1.0 + s * (-1.0 / 6.0 + s * (1.0 / 120.0 + s * (-1.0 / 5040.0 + s * (1.0 / 362_880.0 - s / 39_916_800.0)))))
}

/// The gust at a place, ECEF, at `utc`, in a wind of `wind` (ECEF, m/s)
/// that carries the eddies. `up` is the vertical there. `scales` are
/// turbulences of different causes, which add as their energies do.
/// `span` is the aircraft's, m; 0 for the air at the point itself.
pub fn at(scales: &[Scale], pos: DVec3, up: DVec3, wind: DVec3, utc: f64, span: f64) -> Gust {
    let w = &*FIELD;
    // Each band's amplitudes, horizontal and vertical.
    let (mut level, mut vertical) = ([0.0; BANDS], [0.0; BANDS]);
    let mut any = false;
    for s in scales.iter().filter(|s| s.level > NEGLIGIBLE || s.vertical > NEGLIGIBLE) {
        any = true;
        for (sigma, length, to) in [(s.level, s.level_length, &mut level), (s.vertical, s.vertical_length, &mut vertical)] {
            let log = length.log2();
            for (to, band) in to.iter_mut().zip(&w.log) {
                let at = ((band + log - LEAST) * BANDS_PER_OCTAVE * ENTRIES as f64).clamp(0.0, SHARES as f64 - 1.0);
                let (i, t) = (at as usize, at.fract());
                *to += sigma * sigma * (SHARE[i] * (1.0 - t) + SHARE[i + 1] * t);
            }
        }
    }
    if !any {
        return Gust::NONE;
    }

    // Each wave's cosine and sine now, times how far it has grown.
    let (mut cosine, mut sine_) = ([0.0; WAVES], [0.0; WAVES]);
    for i in 0..WAVES {
        let lived = utc * w.rate[i] + w.life[i];
        // From -1/2 to 1/2 through its life, the `lives`th.
        let through = wrapped(lived);
        let lives = lived - through;
        let since = through / w.rate[i];
        let k = [w.k[0][i], w.k[1][i], w.k[2][i]];
        let phase = k[0] * (pos.x - wind.x * since) + k[1] * (pos.y - wind.y * since) + k[2] * (pos.z - wind.z * since);
        let p = wrapped(phase + w.phase[i] + wrapped(lives * w.step[i]));
        let grown = std::f64::consts::SQRT_2 * sine(0.25 - 0.5 * through.abs());
        let folded = 0.25 - (p.abs() - 0.25).abs();
        cosine[i] = grown * sine(0.25 - p.abs());
        sine_[i] = grown * sine(folded).copysign(p);
    }

    let (mut velocity, mut lift) = (DVec3::ZERO, 0.0);
    let (mut gradient, mut slope) = (DMat3::ZERO, DVec3::ZERO);
    for band in 0..BANDS {
        let (h, v) = (level[band].sqrt(), vertical[band].sqrt());
        let k = w.number[band];
        // What is left of the eddies averaged over the aircraft: of their
        // velocity; and of their gradient, so that a flight through it
        // meets the rolling gusts of MIL-F-8785C, 3.7.5, whose filter goes
        // by the wave number along the flight and not the eddy's own.
        let point = 1.0 / (1.0 + (k * span / 6.0).powi(2)).sqrt();
        let across = TAU / (1.0 + (2.0 * span * k / PI).powi(2)).sqrt();
        for i in 3 * band..3 * band + 3 {
            let of = |v: &[[f64; WAVES]; 3]| DVec3::new(v[0][i], v[1][i], v[2][i]);
            let (a, b, k) = (of(&w.cosine), of(&w.sine), of(&w.k) * across);
            let along = (a * cosine[i] + b * sine_[i]) * point;
            let change = b * cosine[i] - a * sine_[i];
            let (rise, steeper) = (along.dot(up) * (v - h), change.dot(up) * (v - h));
            velocity += along * h;
            lift += rise;
            gradient += DMat3::from_cols(change * (h * k.x), change * (h * k.y), change * (h * k.z));
            slope += k * steeper;
        }
    }
    Gust {
        velocity: velocity + up * lift,
        gradient: gradient + DMat3::from_cols(up * slope.x, up * slope.y, up * slope.z),
    }
}

/// The turbulence MIL-F-8785C has aircraft flown in.
pub mod mil {
    use super::Scale;

    const FOOT: f64 = 0.3048;
    const KNOT: f64 = 1852.0 / 3600.0;

    /// How rough it is: the wind 20 feet up that makes it near the ground
    /// (section 3.7.3.4), and the turbulence aloft that is met as seldom
    /// (figure 7).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Severity {
        Light,
        Moderate,
        Severe,
    }

    /// Figure 7's heights, ft, and its standard deviations, ft/s, met one
    /// time in 10, in 10³ and in 10⁵, as JSBSim's FGWinds has read them.
    const HEIGHTS: [f64; 12] = [500.0, 1750.0, 3750.0, 7500.0, 15e3, 25e3, 35e3, 45e3, 55e3, 65e3, 75e3, 80e3];
    const LIGHT: [f64; 12] = [4.2, 3.6, 3.3, 1.6, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    const MODERATE: [f64; 12] = [8.6, 9.6, 10.6, 10.1, 8.0, 6.6, 5.0, 4.2, 2.7, 0.0, 0.0, 0.0];
    const SEVERE: [f64; 12] = [15.6, 17.6, 23.0, 23.6, 22.1, 20.0, 16.0, 15.1, 12.1, 7.9, 6.2, 5.1];

    impl Severity {
        /// The wind 20 feet up, m/s.
        pub fn wind(self) -> f64 {
            KNOT * match self {
                Severity::Light => 15.0,
                Severity::Moderate => 30.0,
                Severity::Severe => 45.0,
            }
        }

        /// The standard deviation aloft, m/s, `altitude` m above the sea.
        pub fn aloft(self, altitude: f64) -> f64 {
            let row = match self {
                Severity::Light => LIGHT,
                Severity::Moderate => MODERATE,
                Severity::Severe => SEVERE,
            };
            let h = altitude / FOOT;
            let i = HEIGHTS.partition_point(|&x| x <= h).clamp(1, HEIGHTS.len() - 1);
            let t = ((h - HEIGHTS[i - 1]) / (HEIGHTS[i] - HEIGHTS[i - 1])).clamp(0.0, 1.0);
            FOOT * (row[i - 1] + (row[i] - row[i - 1]) * t)
        }

        pub fn scale(self, height: f64, altitude: f64) -> Scale {
            scale(height, 0.1 * self.wind(), self.aloft(altitude))
        }
    }

    /// Von Kármán's length aloft, ft (section 3.7.2.1).
    const ALOFT: f64 = 2500.0;

    /// The turbulence `height` m above the ground where the vertical
    /// component is `low` near the ground and every component `high` above
    /// 2000 ft: section 3.7.3.4 to 1000 ft, linear between the two.
    pub fn scale(height: f64, low: f64, high: f64) -> Scale {
        let h = height / FOOT;
        let near = h.clamp(10.0, 1000.0);
        let c = 0.177 + 0.000_823 * near;
        let t = ((h - 1000.0) / 1000.0).clamp(0.0, 1.0);
        let mix = |a: f64, b: f64| a + (b - a) * t;
        Scale {
            level: mix(low / c.powf(0.4), high),
            level_length: FOOT * mix(near / c.powf(1.2), ALOFT),
            vertical: mix(low, high),
            vertical_length: FOOT * mix(near, ALOFT),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: DVec3 = DVec3::new(-2.7e6, -4.3e6, 3.85e6);
    const NOW: f64 = 1_776_718_800.0;

    fn axes() -> (DVec3, DVec3, DVec3) {
        let up = HERE.normalize();
        let east = DVec3::Z.cross(up).normalize();
        (east, up.cross(east), up)
    }

    fn even(sigma: f64, length: f64) -> Scale {
        Scale { level: sigma, level_length: length, vertical: sigma, vertical_length: length }
    }

    /// The power of `x`, `dt` apart, about the frequency `f` (cycles a
    /// step's unit): one-sided, per cycle, over a Hann window.
    fn power(x: &[f64], dt: f64, f: f64) -> f64 {
        let n = x.len() as f64;
        let (mut re, mut im) = (0.0, 0.0);
        for (i, x) in x.iter().enumerate() {
            let window = 1.0 - (TAU * i as f64 / n).cos();
            let (s, c) = (TAU * f * i as f64 * dt).sin_cos();
            (re, im) = (re + window * x * c, im + window * x * s);
        }
        2.0 * dt * (re * re + im * im) / (1.5 * n)
    }

    /// The mean over many straight flights, every way through the air, of
    /// the power of what `of` reads from the gust with the flight's axes
    /// (ahead, right and up), in bands half an octave wide about `numbers`,
    /// rad/m, as Φ(Ω) per rad/m.
    fn spectrum(scale: Scale, span: f64, numbers: &[f64], of: impl Fn(&Gust, DMat3) -> f64 + Sync) -> Vec<f64> {
        let (east, north, _) = axes();
        const FLIGHTS: usize = 512;
        let flights: Vec<usize> = (0..FLIGHTS).collect();
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        let one = |flight: usize| {
            let axes = turned([0, 1, 2].map(|n| xxh32(7, &[flight as u32, n]) as f64 / 4_294_967_296.0));
            let from = HERE + east * (3e4 * (flight % 10) as f64) + north * (4e4 * (flight / 10) as f64);
            numbers
                .iter()
                .map(|&number| {
                    // Twelve waves long; sampled so finely that the short
                    // eddies between samples do not pass for long ones.
                    let samples = (0.3 / number).clamp(16.0, 128.0);
                    let (step, n) = (TAU / number / samples, samples as usize * 12);
                    let x: Vec<f64> = (0..n)
                        .map(|i| of(&at(&[scale], from + axes.x_axis * (i as f64 * step), axes.z_axis, DVec3::ZERO, NOW + 977.0 * flight as f64, span), axes))
                        .collect();
                    let mean = [0.84, 0.92, 1.0, 1.09, 1.19].map(|by| power(&x, step, by * number / TAU)).iter().sum::<f64>() / 5.0;
                    mean / TAU
                })
                .collect::<Vec<f64>>()
        };
        let sums = std::thread::scope(|scope| {
            let workers: Vec<_> = flights.chunks(flights.len().div_ceil(threads)).map(|c| scope.spawn(|| c.iter().map(|&f| one(f)).collect::<Vec<_>>())).collect();
            workers.into_iter().flat_map(|w| w.join().unwrap()).fold(vec![0.0; numbers.len()], |sum, x| sum.iter().zip(x).map(|(a, b)| a + b).collect())
        });
        sums.iter().map(|s| s / flights.len() as f64).collect()
    }

    /// MIL-F-8785C, 3.7.1.1: von Kármán's spectra along a flight.
    fn along(sigma: f64, l: f64, number: f64) -> f64 {
        sigma * sigma * 2.0 * l / PI / (1.0 + (A * l * number).powi(2)).powf(5.0 / 6.0)
    }
    fn across(sigma: f64, l: f64, number: f64) -> f64 {
        let x = (A * l * number).powi(2);
        sigma * sigma * l / PI * (1.0 + 8.0 / 3.0 * x) / (1.0 + x).powf(11.0 / 6.0)
    }

    #[test]
    fn its_spectra_are_von_karmans() {
        let (sigma, l) = (1.5, 200.0);
        let numbers = [0.002, 0.005, 0.01, 0.03, 0.1, 0.2];
        for (name, got, law) in [
            ("along", spectrum(even(sigma, l), 0.0, &numbers, |g, to| g.velocity.dot(to.x_axis)), along as fn(f64, f64, f64) -> f64),
            ("to the side", spectrum(even(sigma, l), 0.0, &numbers, |g, to| g.velocity.dot(to.y_axis)), across),
            ("up", spectrum(even(sigma, l), 0.0, &numbers, |g, to| g.velocity.dot(to.z_axis)), across),
        ] {
            let ratios: Vec<f64> = numbers.iter().zip(got).map(|(number, got)| got / law(sigma, l, *number)).collect();
            println!("{name}: {ratios:.2?}");
            assert!(ratios.iter().all(|r| (0.8..1.2).contains(r)), "{name}: {ratios:.2?} of the spectrum");
        }
    }

    /// 3.7.5's rolling gust, a vertical gust that differs along the span:
    /// Φ_p = σ_w²/L_w · 0.8 (π L_w / 4b)^(1/3) / (1 + (4bΩ/π)²).
    #[test]
    fn it_rolls_an_aircraft_as_the_specification_has_it() {
        let (sigma, l) = (1.5, 300.0);
        for span in [10.0, 30.0] {
            let law = |number: f64| sigma * sigma / l * 0.8 * (PI * l / (4.0 * span)).cbrt() / (1.0 + (4.0 * span * number / PI).powi(2));
            let numbers = [0.01, 0.03, 0.06];
            let got = spectrum(even(sigma, l), span, &numbers, |g, to| (g.gradient * to.y_axis).dot(to.z_axis));
            let ratios: Vec<f64> = numbers.iter().zip(got).map(|(number, got)| got / law(*number)).collect();
            assert!(ratios.iter().all(|r| (0.65..1.7).contains(r)), "{span} m: {ratios:.2?} of the spectrum");
        }
    }

    /// Standard deviations over many places and times.
    fn deviations(scales: &[Scale]) -> DVec3 {
        let (east, north, up) = axes();
        let n = 40_000;
        let sum = (0..n).fold(DVec3::ZERO, |sum, i| {
            let i = i as f64;
            let p = HERE + east * (i * 4_801.7 % 2e5) + north * (i * 7_919.3 % 2e5);
            let v = at(scales, p, up, DVec3::ZERO, NOW + i * 61.7, 0.0).velocity;
            sum + DVec3::new(v.dot(east), v.dot(north), v.dot(up)).powf(2.0)
        });
        (sum / n as f64).powf(0.5)
    }

    #[test]
    fn it_is_as_strong_as_it_is_asked_to_be() {
        let got = deviations(&[even(2.0, 300.0)]);
        assert!((got - DVec3::splat(2.0)).abs().max_element() < 0.12, "{got}");
        let got = deviations(&[Scale { level: 2.0, level_length: 200.0, vertical: 1.0, vertical_length: 60.0 }]);
        assert!((got - DVec3::new(2.0, 2.0, 1.0)).abs().max_element() < 0.12, "{got}");
        // Two causes add as energies.
        let got = deviations(&[even(3.0, 300.0), even(4.0, 100.0)]);
        assert!((got - DVec3::splat(5.0)).abs().max_element() < 0.3, "{got}");
        assert_eq!(at(&[even(0.0, 300.0)], HERE, DVec3::Z, DVec3::ZERO, NOW, 10.0), Gust::NONE);
    }

    /// The gradient is the velocity's own, and the air is not squeezed.
    #[test]
    fn its_gradient_is_its_own() {
        let (east, north, up) = axes();
        let s = [even(2.0, 300.0)];
        let v = |p: DVec3| at(&s, p, up, DVec3::X * 5.0, NOW, 0.0).velocity;
        let g = at(&s, HERE, up, DVec3::X * 5.0, NOW, 0.0).gradient;
        for d in [east, north, up] {
            let by = (v(HERE + d * 0.02) - v(HERE - d * 0.02)) / 0.04;
            assert!((by - g * d).length() < 1e-2 * g.x_axis.length().max(0.1), "{by} against {}", g * d);
        }
        let trace = g.x_axis.x + g.y_axis.y + g.z_axis.z;
        assert!(trace.abs() < 1e-9, "{trace}");
    }

    /// It goes with the wind: seen from a balloon it changes slowly, and
    /// it never jumps, not where a wave is born again.
    #[test]
    fn it_goes_with_the_wind_and_never_jumps() {
        let (east, _, up) = axes();
        let (s, wind) = ([even(1.5, 300.0)], east * 12.0);
        let mean = |by: DVec3| {
            let v: Vec<DVec3> = (0..20_000).map(|i| at(&s, HERE + by * (i as f64 * 0.01), up, wind, NOW + i as f64 * 0.01, 0.0).velocity).collect();
            let steps = v.windows(2).map(|w| (w[1] - w[0]).length());
            (steps.clone().sum::<f64>() / 200.0, steps.fold(0.0, f64::max))
        };
        let ((carried, most), (stood, _)) = (mean(wind), mean(DVec3::ZERO));
        assert!(carried < 0.4 * stood && most < 0.05, "{carried} m/s² carried, {stood} standing, {most} m/s at most in 10 ms");
    }

    /// The levels against the specification's figures, ft and ft/s.
    #[test]
    fn the_specifications_levels() {
        let foot = 0.3048;
        let near = |a: f64, b: f64| (a / b - 1.0).abs() < 0.01;
        // At 1000 ft all three are one, from the 20-foot wind; at 100 ft
        // σ_u/σ_w = 1/(0.177+0.0823)^0.4 = 1.716.
        let s = mil::Severity::Moderate.scale(1000.0 * foot, 1000.0 * foot);
        assert!(near(s.vertical / foot, 5.06) && near(s.level, s.vertical) && near(s.level_length / foot, 1000.0), "{s:?}");
        let s = mil::Severity::Severe.scale(100.0 * foot, 100.0 * foot);
        assert!(near(s.vertical / foot, 7.6) && near(s.level / s.vertical, 1.716) && near(s.vertical_length / foot, 100.0), "{s:?}");
        let s = mil::Severity::Severe.scale(9000.0 * foot, 15_000.0 * foot);
        assert!(near(s.vertical / foot, 22.1) && near(s.level_length / foot, 2500.0), "{s:?}");
        assert_eq!(mil::Severity::Light.aloft(20_000.0), 0.0);
    }
}
