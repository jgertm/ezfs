//! The ground's reflection of a distant sound: what a microphone near the
//! ground hears of a source is its straight sound and, a little later, the
//! same sound off the ground. The two make bands in the spectrum of a noise,
//! which move as the source does.
//!
//! The simulator has it outside for each camera (`Below`, `Echo`), and makes
//! it sample by sample (`Return`). The comparison with recordings has that of
//! the recording's place (`Ground`, sound/README.md), so that it is not taken for the
//! sound of the aircraft.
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
use crate::synth::{gain, lowpass, now_and_next};
use std::f64::consts::{PI, TAU};
use std::sync::OnceLock;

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

/// What the ground returns of a spherical wave of `f` Hz and number `k` that
/// comes in at an angle of this sine, `around` its whole way: over the wave,
/// for the time factor exp(-i w t).
fn factor(w: &Faddeeva, f: f64, k: f64, sine: f64, around: f64, resistivity: f64, layer: Option<f64>) -> C {
    let x = 1000.0 * f / resistivity;
    let mut admittance = C(1.0, 0.0).over(C(1.0 + 9.08 * x.powf(-0.75), 11.9 * x.powf(-0.73)));
    if let Some(depth) = layer {
        // The impedance Z becomes Z coth(-i k d), k the wave's number in the ground.
        let within = C(10.3 * x.powf(-0.59), -(1.0 + 10.8 * x.powf(-0.7))).times(k * depth);
        admittance = admittance.mul(tanh(within));
    }
    let (more, less) = (C(sine, 0.0).add(admittance), C(sine, 0.0).add(admittance.times(-1.0)));
    let plane = less.over(more);
    let numerical = C(0.0, k * around / 2.0).root().mul(more);
    let loss = C(1.0, 0.0).add(C(0.0, PI.sqrt()).mul(numerical).mul(w.at(numerical)));
    plane.add(C(1.0 - plane.0, -plane.1).mul(loss))
}

/// Flow resistivities, Pa s/m^2: those of the classes D ("normal uncompacted
/// ground (forest floors, pasture field)"), G ("normal hard surfaces (most
/// normal asphalt, concrete)") and H ("very hard and dense surfaces (dense
/// asphalt, concrete, water)") of Directive (EU) 2015/996, table 2.5.a.
pub const GRASS: f64 = 2e5;
pub const PAVED: f64 = 2e7;
pub const WATER: f64 = 2e8;

/// The ground that returns an aircraft's sound to a listener outside: the
/// plane of it where the sound meets it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Below {
    /// Away from the ground, a unit vector, body axes.
    pub up: [f64; 3],
    /// The propeller's hub over that plane, m.
    pub height: f64,
    /// Its flow resistivity, Pa s/m^2. 0 for no ground.
    pub resistivity: f64,
}

/// The ground's return of a sound, for the synthesiser: so much later, through
/// one-pole low-passes at `POLES` with these gains, the last the gain of the
/// sound as it is. The gains may be 0, for none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Echo {
    /// s.
    pub delay: f64,
    pub gains: [f64; POLES.len() + 1],
    /// How far the air's turbulence moves the delay, rms, s.
    pub wander: f64,
}

/// Low-passes at fixed corners, Hz: their gains can move without a click, and
/// no gains make them unstable.
pub const POLES: [f64; 5] = [40.0, 200.0, 800.0, 3000.0, 10_000.0];

/// The return fades between these delays, s: far over the ground it is weak,
/// and the synthesiser remembers no more.
const FADE: [f64; 2] = [0.17, 0.34];

/// `Air::turbulence` in the simulator: a recording's of a T-38 (RtKuFjLUrzM,
/// 111 to 117 s). It keeps the return's power: the delay wanders by so much
/// that its mean over the wandering is exp(-turbulence f^2 d).
const TURBULENCE: f64 = 2.4e-10;
/// It grows no more from this distance on, m.
const TURBULENT: f64 = 3000.0;

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// How far the sound has come that a listener at `to` from its source hears
/// now, the source at `mach` through the air, slower than the sound.
fn way(to: [f64; 3], mach: [f64; 3]) -> f64 {
    let (along, slow) = (dot(to, mach), 1.0 - dot(mach, mach));
    (along + (along * along + slow * dot(to, to)).sqrt()) / slow
}

impl Below {
    /// Its return for a listener at `listener` of a source at `source`, both from the
    /// hub, m, the aircraft at `mach` through the air: that of the source's
    /// mirror image in the plane.
    pub fn echo(&self, source: [f64; 3], listener: [f64; 3], mach: [f64; 3], speed_of_sound: f64) -> Echo {
        let hears = self.height + dot(listener, self.up);
        let to: [f64; 3] = std::array::from_fn(|i| listener[i] - source[i]);
        let image = std::array::from_fn(|i| to[i] - 2.0 * hears * self.up[i]);
        let (straight, around) = (way(to, mach), way(image, mach));
        // The source's height where the returned sound left it.
        let left = self.height + dot(source, self.up) - around * dot(mach, self.up);
        let delay = (around - straight) / speed_of_sound;
        let t = ((delay - FADE[0]) / (FADE[1] - FADE[0])).clamp(0.0, 1.0);
        let level = straight / around * (1.0 - t * t * (3.0 - 2.0 * t));
        if self.resistivity <= 0.0 || hears <= 0.0 || left <= 0.0 || delay <= 0.0 || level <= 0.0 {
            return Echo::default();
        }
        let sine = ((left + hears) / around).min(1.0);
        let wander = (2.0 * TURBULENCE * straight.min(TURBULENT)).sqrt() / TAU;
        Echo { delay, gains: fitted(sine, around, self.resistivity, speed_of_sound).map(|g| g * level), wander }
    }
}

/// The low-passes' gains whose sum is nearest to the ground's `factor`, by
/// least squares at frequencies from `FROM` Hz, a third of an octave apart.
fn fitted(sine: f64, around: f64, resistivity: f64, c: f64) -> [f64; POLES.len() + 1] {
    const N: usize = POLES.len() + 1;
    const FROM: f64 = 31.25;
    const POINTS: i32 = 27;
    static SERIES: OnceLock<Faddeeva> = OnceLock::new();
    let w = SERIES.get_or_init(Faddeeva::new);
    let mut m = [[0.0; N + 1]; N];
    for i in 0..POINTS {
        let f = FROM * 2f64.powf(i as f64 / 3.0);
        let q = factor(w, f, TAU * f / c, sine, around, resistivity, None);
        // Of the time factor exp(i w t).
        let basis: [C; N] = std::array::from_fn(|n| POLES.get(n).map_or(C(1.0, 0.0), |p| C(1.0, 0.0).over(C(1.0, f / p))));
        for (row, a) in m.iter_mut().zip(basis) {
            for (cell, b) in row.iter_mut().zip(basis.iter().chain([&C(q.0, -q.1)])) {
                *cell += a.0 * b.0 + a.1 * b.1;
            }
        }
    }
    // Normal equations, by elimination: positive definite, so without pivots.
    for i in 0..N {
        for j in 0..N {
            if j != i {
                let k = m[j][i] / m[i][i];
                for c in i..=N {
                    m[j][c] -= k * m[i][c];
                }
            }
        }
    }
    std::array::from_fn(|i| m[i][N] / m[i][i])
}

/// How long the delay takes to follow the geometry, s, twice in turn: the
/// page sends that each frame, and the steps would be heard.
const FOLLOW: f64 = 0.05;
/// A delay that changes by more than this between two calls, s, is another
/// camera's: the one return fades into the other over `CUT` s.
const JUMP: f64 = 0.003;
const CUT: f64 = 0.02;
/// How long the turbulence's eddies last on the way, s, as `FLUTTER_MEMORY`.
const EDDIES: f64 = 0.05;

/// The ground's return, sample by sample: what the synthesiser keeps for it.
pub struct Return {
    rate: f64,
    /// The sound as it was, a ring of a power of two.
    past: Vec<f32>,
    /// The delay now, after its first and its second following, that before
    /// the last cut, and how far the one has faded into the other.
    delay: [f64; 2],
    before: f64,
    faded: f64,
    /// The delay last asked for.
    asked: f64,
    wander: f64,
    gains: [f64; POLES.len() + 1],
    states: [f64; POLES.len()],
    corners: [f64; POLES.len()],
    key: u32,
    /// The turbulence's value before and after now, and which they are.
    eddy: (u64, [f64; 2]),
}

impl Return {
    pub fn new(rate: f64, key: u32) -> Return {
        Return {
            rate,
            past: vec![0.0; ((FADE[1] * 1.1 * rate) as usize).next_power_of_two()],
            delay: [0.0; 2],
            before: 0.0,
            faded: 1.0,
            asked: 0.0,
            wander: 0.0,
            gains: Default::default(),
            states: Default::default(),
            corners: POLES.map(|f| gain(f, rate)),
            key,
            eddy: (u64::MAX, [0.0; 2]),
        }
    }

    /// Heads for `echo` from here on. Whether there is anything to hear.
    pub fn begin(&mut self, echo: &Echo) -> bool {
        let silent = self.gains.iter().all(|g| g.abs() < 1e-6);
        if echo.gains.iter().all(|g| *g == 0.0) {
            if silent {
                self.gains = Default::default();
                self.states = Default::default();
            }
            return !silent;
        }
        if silent {
            (self.delay, self.faded, self.asked) = ([echo.delay; 2], 1.0, echo.delay);
            self.wander = echo.wander;
        } else if (echo.delay - self.asked).abs() > JUMP {
            // One at a time: the next waits for the end of this one.
            if self.faded >= 1.0 {
                (self.before, self.faded, self.delay, self.asked) = (self.delay[1], 0.0, [echo.delay; 2], echo.delay);
            }
        } else {
            self.asked = echo.delay;
        }
        true
    }

    /// Sample `n` is `x`: keeps it.
    pub fn keep(&mut self, x: f64, n: u64) {
        let mask = self.past.len() as u64 - 1;
        self.past[(n & mask) as usize] = x as f32;
    }

    /// The sound `delay` s before sample `n`, by the cubic through the four
    /// samples about it (Catmull and Rom's).
    fn at(&self, delay: f64, n: u64) -> f64 {
        let mask = self.past.len() - 1;
        let back = (delay * self.rate).clamp(0.0, (self.past.len() - 4) as f64);
        let (whole, t) = (back as usize, back.fract());
        let past = |i: usize| self.past[(n as usize).wrapping_sub(i) & mask] as f64;
        let (b, c) = (past(whole), past(whole + 1));
        if whole == 0 {
            return b + t * (c - b);
        }
        let (a, d) = (past(whole - 1), past(whole + 2));
        b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
    }

    /// The return at sample `n`, which `keep` has; the gains follow by `follow`.
    pub fn next(&mut self, echo: &Echo, n: u64, follow: f64) -> f64 {
        let k = 1.0 / (FOLLOW * self.rate);
        self.delay[0] += k * (self.asked - self.delay[0]);
        self.delay[1] += k * (self.delay[0] - self.delay[1]);
        self.wander += follow * (echo.wander - self.wander);
        let t = n as f64 / (EDDIES * self.rate);
        if self.eddy.0 != t as u64 {
            self.eddy = (t as u64, [0.0, 1.0].map(|i| SMOOTHED * now_and_next(self.key, t.floor() + i, 0)));
        }
        let t = t.fract();
        let [a, b] = self.eddy.1;
        let moved = self.wander * (a + t * t * (3.0 - 2.0 * t) * (b - a));
        let mut x = self.at(self.delay[1] + moved, n);
        if self.faded < 1.0 {
            x = self.faded * x + (1.0 - self.faded) * self.at(self.before + moved, n);
            self.faded += 1.0 / (CUT * self.rate);
        }
        let mut y = 0.0;
        for (i, (g, aim)) in self.gains.iter_mut().zip(&echo.gains).enumerate() {
            *g += follow * (aim - *g);
            y += *g * self.states.get_mut(i).map_or(x, |s| lowpass(x, s, self.corners[i]));
        }
        y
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
        let q = factor(w, f, k, sine, around, self.resistivity, self.layer).times(straight / around);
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
    fn the_low_passes_are_the_ground() {
        let w = Faddeeva::new();
        let mut worst = 0.0f64;
        for resistivity in [2e5, 2e7, 2e8] {
            for (heights, distance) in [(3.0, 15.0), (20.0, 15.0), (60.0, 15.0), (8.0, 60.0), (30.0, 300.0), (100.0, 300.0), (100.0, 3000.0)] {
                let around = f64::hypot(heights, distance);
                let gains = fitted(heights / around, around, resistivity, 340.0);
                let mut most = 0.0f64;
                for i in 0..80 {
                    let f = 40.0 * 2f64.powf(i as f64 / 10.0);
                    let q = factor(&w, f, TAU * f / 340.0, heights / around, around, resistivity, None);
                    let sum = POLES.iter().zip(gains).fold(C(gains[POLES.len()], 0.0), |sum, (p, g)| sum.add(C(g, 0.0).over(C(1.0, f / p))));
                    most = most.max((sum.0 - q.0).hypot(sum.1 + q.1));
                }
                println!("{resistivity:.0e} Pa s/m^2, {heights} m over {distance} m: within {most:.3} of the wave, {gains:.2?}");
                worst = worst.max(most);
            }
        }
        assert!(worst < 0.1, "{worst}");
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
