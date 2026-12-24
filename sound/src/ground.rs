//! The ground's reflection of a distant sound: what a microphone near the
//! ground hears of a source is its straight sound and, a little later, the
//! same sound off the ground. The two make bands in the spectrum of a noise,
//! which move as the source does.
//!
//! The simulator does not have it. The comparison with recordings does
//! (sound/README.md), so that a recording's place is not taken for the sound
//! of the aircraft.
//!
//! The ground's impedance is Delany and Bazley's ("Acoustical properties of
//! fibrous absorbent materials", Applied Acoustics 3, 1970) from its flow
//! resistivity, as Chessell has it for a ground ("Propagation of noise along
//! a finite impedance boundary", J. Acoust. Soc. Am. 62, 1977, eqs. (3) to
//! (6)), with his reflection of a spherical wave. A thin layer has the depth's hyperbolic
//! cotangent as well. A hard ground returns the
//! sound as it is. A soft one at a flat angle turns it over, but not at low
//! frequencies.

use crate::spectrum::{absorption_at, fft};
use std::f64::consts::{PI, TAU};

/// A microphone over a ground, and how the source is from it.
#[derive(Clone, Debug, PartialEq)]
pub struct Ground {
    /// The microphone's height, m.
    pub microphone: f64,
    /// The ground's flow resistivity, Pa s/m^2: about 2e5 for grass, and 2e7
    /// for asphalt.
    pub resistivity: f64,
    /// How thick that ground is on a hard one, m, if it is thin, as turf.
    pub layer: Option<f64>,
    /// The source at times, s: its distance along the ground and its height,
    /// m. Straight between.
    pub source: Vec<[f64; 3]>,
    /// The air on the way, for a source far off.
    pub air: Option<Air>,
}

/// What the air does on a long way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Air {
    /// Its temperature, degrees C, which sets what it absorbs at 70 % relative
    /// humidity (`absorption_at`).
    pub temperature: f64,
    /// Turbulence takes the reflection out of step with the straight sound:
    /// at f Hz over d m it leaves exp(-turbulence f^2 d) of `coherence`. The form
    /// is Daigle, Piercy and Embleton's for weak turbulence ("Effects of atmospheric
    /// turbulence on the interference of sound waves near a hard boundary",
    /// J. Acoust. Soc. Am. 64, 1978).
    pub turbulence: f64,
    /// And it makes the sound flutter as its eddies go through the way: the
    /// standard deviation at 2 kHz, dB (`Flutter`).
    pub flutter: f64,
}

/// The flutter's growth with the frequency, its memory, s, and the share
/// that all frequencies have together: in 0.04 s means of a T-38 as it flies away
/// (RtKuFjLUrzM, 111 to 117 s) it is 1.4 dB at 600 Hz and 3.3 dB at 6.7 kHz.
/// Eddies of some metres that the way crosses at the aircraft's speed last as long. A
/// jet's own eddies go past a thousand times faster.
const FLUTTER_GROWTH: f64 = 0.35;
const FLUTTER_MEMORY: f64 = 0.05;
const FLUTTER_TOGETHER: f64 = 0.6;

/// The flutter at a time, dB, at each octave from 31 Hz: from the noise key.
struct Flutter([f64; 11]);

impl Flutter {
    fn at(t: f64, size: f64) -> Flutter {
        let key = noise::xxh32(noise::ENGINE_SOUND.key().0, &[0x666c_7574]);
        let smooth = |part: u32| crate::synth::now_and_next(key, t / FLUTTER_MEMORY, part) * SMOOTHED;
        let all = smooth(0) * FLUTTER_TOGETHER.sqrt();
        Flutter(std::array::from_fn(|i| {
            let own = smooth(1 + i as u32) * (1.0 - FLUTTER_TOGETHER).sqrt();
            size * (31.25 * 2f64.powi(i as i32) / 2000.0).powf(FLUTTER_GROWTH) * (all + own)
        }))
    }

    fn db(&self, f: f64) -> f64 {
        let x = (f / 31.25).max(1.0).log2().min(9.999);
        let i = x as usize;
        self.0[i] + (x - i as f64) * (self.0[i + 1] - self.0[i])
    }
}

/// Between its random values a smooth step's variance is less than one: what
/// makes it one over all times.
const SMOOTHED: f64 = 1.16;

/// How much of the reflection is in step with the straight sound: a jet is
/// not a point and the air is not still. Fitted to two recordings of a T-38
/// (RtKuFjLUrzM, 66 to 70 s and 111 to 125 s).
const COHERENCE: f64 = 0.95;

const SPEED_OF_SOUND: f64 = 343.0;

#[derive(Clone, Copy)]
struct C(f64, f64);

impl C {
    fn add(self, o: C) -> C {
        C(self.0 + o.0, self.1 + o.1)
    }
    fn mul(self, o: C) -> C {
        C(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    fn times(self, k: f64) -> C {
        C(self.0 * k, self.1 * k)
    }
    fn over(self, o: C) -> C {
        self.mul(C(o.0, -o.1)).times(1.0 / (o.0 * o.0 + o.1 * o.1))
    }
    /// The root with a positive real part.
    fn root(self) -> C {
        let r = self.0.hypot(self.1);
        C(((r + self.0) / 2.0).max(0.0).sqrt(), ((r - self.0) / 2.0).max(0.0).sqrt().copysign(self.1))
    }
}

fn tanh(z: C) -> C {
    let (e, (sin, cos)) = ((-2.0 * z.0).exp(), (-2.0 * z.1).sin_cos());
    let back = C(e * cos, e * sin);
    C(1.0 - back.0, -back.1).over(C(1.0 + back.0, back.1))
}

/// The Faddeeva function's series: Weideman, "Computation of the complex
/// error function", SIAM J. Numer. Anal. 31 (1994), its program `cef`.
struct Faddeeva {
    l: f64,
    a: [f64; Faddeeva::N],
}

impl Faddeeva {
    const N: usize = 32;

    fn new() -> Faddeeva {
        let l = (Self::N as f64 / 2f64.sqrt()).sqrt();
        let m = 2 * Self::N as i32;
        let a = std::array::from_fn(|n| {
            (1 - m..m)
                .map(|k| {
                    let theta = k as f64 * PI / m as f64;
                    let t = l * (theta / 2.0).tan();
                    (-t * t).exp() * (l * l + t * t) * ((n + 1) as f64 * theta).cos()
                })
                .sum::<f64>()
                / (2 * m) as f64
        });
        Faddeeva { l, a }
    }

    /// In the upper half of the plane.
    fn at(&self, z: C) -> C {
        let below = C(self.l + z.1, -z.0);
        let ratio = C(self.l - z.1, z.0).over(below);
        let p = self.a.iter().rev().fold(C(0.0, 0.0), |p, a| p.mul(ratio).add(C(*a, 0.0)));
        p.times(2.0).over(below.mul(below)).add(C(1.0 / PI.sqrt(), 0.0).over(below))
    }
}

impl Ground {
    fn source(&self, t: f64) -> [f64; 2] {
        let next = self.source.iter().position(|s| s[0] > t).unwrap_or(self.source.len());
        let (a, b) = (self.source[next.max(1) - 1], self.source[next.min(self.source.len() - 1)]);
        let k = if b[0] > a[0] { ((t - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0) } else { 0.0 };
        [a[1] + k * (b[1] - a[1]), a[2] + k * (b[2] - a[2])]
    }

    /// The pressure with the ground over that without, at `f` Hz, with `coherence`.
    fn gain(&self, w: &Faddeeva, f: f64, [distance, height]: [f64; 2], coherence: f64) -> f64 {
        let straight = distance.hypot(height - self.microphone);
        let around = distance.hypot(height + self.microphone);
        let sine = (height + self.microphone) / around;
        let k = TAU * f / SPEED_OF_SOUND;
        // Of the time factor exp(-i w t).
        let x = 1000.0 * f / self.resistivity;
        let mut admittance = C(1.0, 0.0).over(C(1.0 + 9.08 * x.powf(-0.75), 11.9 * x.powf(-0.73)));
        if let Some(depth) = self.layer {
            // The impedance Z becomes Z coth(-i k d), k the wave's number in the ground.
            let within = C(10.3 * x.powf(-0.59), -(1.0 + 10.8 * x.powf(-0.7))).times(k * depth);
            admittance = admittance.mul(tanh(within));
        }
        let (more, less) = (C(sine, 0.0).add(admittance), C(sine, 0.0).add(admittance.times(-1.0)));
        let plane = less.over(more);
        let numerical = C(0.0, k * around / 2.0).root().mul(more);
        let loss = C(1.0, 0.0).add(C(0.0, PI.sqrt()).mul(numerical).mul(w.at(numerical)));
        let q = plane.add(C(1.0 - plane.0, -plane.1).mul(loss)).times(straight / around);
        let (sin, cos) = (k * (around - straight)).sin_cos();
        let q = q.mul(C(cos, sin));
        (1.0 + q.0 * q.0 + q.1 * q.1 + 2.0 * coherence * q.0).max(0.0).sqrt()
    }

    /// `x` as heard over the ground: the levels alone, not the phases.
    pub fn heard(&self, x: &[f32], rate: f64) -> Vec<f32> {
        // Short enough for the flutter.
        if self.air.is_some() { self.filtered::<2048>(x, rate) } else { self.filtered::<4096>(x, rate) }
    }

    fn filtered<const N: usize>(&self, x: &[f32], rate: f64) -> Vec<f32> {
        let hop = N / 4;
        let w = Faddeeva::new();
        let window: Vec<f64> = (0..N).map(|i| (PI * (i as f64 + 0.5) / N as f64).sin()).collect();
        let mut out = vec![0.0; x.len() + 2 * N];
        // Padded by a window at each end, so that every sample is in four.
        for start in (0..x.len() + N).step_by(hop) {
            let at = |i: usize| (start + i).checked_sub(N).and_then(|i| x.get(i)).map_or(0.0, |v| *v as f64);
            let mut re: Vec<f64> = (0..N).map(|i| window[i] * at(i)).collect();
            let mut im = vec![0.0; N];
            fft(&mut re, &mut im);
            let t = (start as f64 - N as f64 / 2.0) / rate;
            let place = self.source(t);
            let flutter = self.air.map(|a| Flutter::at(t.max(0.0), a.flutter));
            for k in 0..=N / 2 {
                let f = k.max(1) as f64 * rate / N as f64;
                let mut g = self.gain(&w, f, place, COHERENCE);
                if let (Some(a), Some(flutter)) = (&self.air, &flutter) {
                    let lost = absorption_at(f, 273.15 + a.temperature, 70.0) * place[0];
                    g = self.gain(&w, f, place, COHERENCE * (-a.turbulence * f * f * place[0]).exp()) * 10f64.powf((flutter.db(f) - lost) / 20.0);
                }
                for k in [k, (N - k) % N].into_iter().take(if k % (N / 2) == 0 { 1 } else { 2 }) {
                    // Conjugated, so that the transform again is the inverse one.
                    (re[k], im[k]) = (re[k] * g, -im[k] * g);
                }
            }
            fft(&mut re, &mut im);
            // The squares of four windows sum to two.
            for i in 0..N {
                out[start + i] += re[i] / N as f64 * window[i] / 2.0;
            }
        }
        (0..x.len()).map(|i| out[i + N] as f32).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_faddeeva_function_has_its_values() {
        // Abramowitz and Stegun, table 7.9.
        for (z, want) in [((0.0, 0.0), (1.0, 0.0)), ((0.0, 1.0), (0.427584, 0.0)), ((1.0, 1.0), (0.304744, 0.208219)), ((3.0, 0.5), (0.037163, 0.1964))] {
            let got = Faddeeva::new().at(C(z.0, z.1));
            assert!((got.0 - want.0).abs() < 1e-3 && (got.1 - want.1).abs() < 5e-3, "{z:?}: {} {}", got.0, got.1);
        }
    }

    #[test]
    fn the_ground_makes_bands() {
        let w = Faddeeva::new();
        let hard = Ground { microphone: 1.5, resistivity: 1e12, layer: None, source: vec![[0.0, 12.0, 1.0]], air: None };
        let db = |g: &Ground, f: f64| 20.0 * g.gain(&w, f, g.source(0.0), 1.0).log10();
        // The way off the ground is this much longer.
        let longer = 12f64.hypot(2.5) - 12f64.hypot(0.5);
        let step = SPEED_OF_SOUND / longer;
        assert!((db(&hard, step) - 5.9).abs() < 0.2 && db(&hard, step / 2.0) < -25.0, "{} {}", db(&hard, step), db(&hard, step / 2.0));
        // Grass at a flat angle: turned over at a high frequency, not at a low one.
        let grass = Ground { microphone: 1.5, resistivity: 1e5, layer: None, source: vec![[0.0, 200.0, 12.0]], air: None };
        assert!(db(&grass, 50.0) > 4.0);
        let first = SPEED_OF_SOUND / (200f64.hypot(13.5) - 200f64.hypot(10.5));
        assert!(db(&grass, first) < db(&grass, 1.5 * first) - 6.0, "{} {}", db(&grass, first), db(&grass, 1.5 * first));
    }

    #[test]
    fn the_flutter_has_its_size() {
        for f in [600.0, 2000.0, 6700.0f64] {
            let x: Vec<f64> = (0..20_000).map(|i| Flutter::at(i as f64 * 0.013, 2.0).db(f)).collect();
            let sd = (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt();
            assert!((0.8..1.15).contains(&(sd / (2.0 * (f / 2000.0).powf(FLUTTER_GROWTH)))), "{f} Hz: {sd:.2} dB");
        }
    }

    #[test]
    fn a_sound_over_the_ground_keeps_its_time_and_length() {
        // A ground so far below that nothing comes back but a weak echo.
        let far = Ground { microphone: 1e5, resistivity: 1e12, layer: None, source: vec![[0.0, 1.0, 1e5]], air: None };
        let x: Vec<f32> = (0..9000).map(|i| (i as f32 * 0.05).sin()).collect();
        let y = far.heard(&x, 48_000.0);
        assert_eq!(x.len(), y.len());
        assert!(x.iter().zip(&y).all(|(a, b)| (a - b).abs() < 0.01));
    }
}
