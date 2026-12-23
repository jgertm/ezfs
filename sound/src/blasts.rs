//! Blast waves: the aircraft's guns and explosions near it.
//!
//! A blast is a pressure that jumps to its peak and falls through zero to
//! an underpressure, p (1 - t/T) exp(-t/T) (F. G. Friedlander, "The
//! diffraction of sound pulses", Proc. R. Soc. A 186, 1946), and after it
//! what the hot gas does, a noise that dies away. A bigger charge is
//! louder and longer by the cube root of its energy (Hopkinson's scaling,
//! as in W. E. Baker, "Explosions in Air", 1973, ch. 3).
//!
//! The levels are estimates. Beside a cannon the pressure is tens of
//! times what the output can carry (`FULL_SCALE`), so the peaks are set
//! for the engine to be heard under them, not from measurements.

use crate::synth::{gain, lowpass, white};

/// A cannon's muzzle blast at 1 m, Pa, and its T, s, at the muzzle energy
/// it is given for, J: a 20 mm shell of 0.13 kg at 850 m/s.
const MUZZLE: (f64, f64, f64) = (1300.0, 1.5e-3, 47_000.0);

/// The noise after a blast: its rms at first over the blast's peak, a
/// shot's and an explosion's, how long it lasts, over T, and its low-pass
/// corner, over 1 / T.
const SHOT: f64 = 0.12;
const FIRE: f64 = 0.4;
const LASTS: f64 = 14.0;
const CORNER: f64 = 5.0;

/// How unlike two shots are, rms over the mean.
const UNLIKE: f64 = 0.15;

/// A blast as it is at the listener: its peak, Pa, and its T, s.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Blast {
    pub peak: f64,
    pub time: f64,
}

impl Blast {
    /// A gun's, of a muzzle energy (J), at a distance (m).
    pub fn muzzle(energy: f64, distance: f64) -> Blast {
        let (peak, time, of) = MUZZLE;
        let size = (energy / of).cbrt();
        Blast { peak: peak * size / distance.max(1.0), time: time * size }
    }

    /// One of a peak at 1 m, Pa, and a T, s, at a distance (m).
    pub fn at(peak: f64, time: f64, distance: f64) -> Blast {
        Blast { peak: peak / distance.max(1.0), time }
    }
}

/// What is heard of guns and explosions.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Blasts {
    /// Rounds a second that the guns fire, all together, and one's blast.
    pub rate: f64,
    pub shot: Blast,
    /// The explosions heard since the start, and the last one's blast.
    pub bursts: f64,
    pub burst: Blast,
}

/// The number of `Blasts::words`.
pub const WORDS: usize = 6;

impl Blasts {
    pub fn words(&self) -> [f64; WORDS] {
        [self.rate, self.shot.peak, self.shot.time, self.bursts, self.burst.peak, self.burst.time]
    }

    pub fn from_words(w: [f64; WORDS]) -> Blasts {
        Blasts { rate: w[0], shot: Blast { peak: w[1], time: w[2] }, bursts: w[3], burst: Blast { peak: w[4], time: w[5] } }
    }
}

/// Blasts of one kind dying away, the later over the earlier: exp(-t/T)
/// and t/T exp(-t/T) of all together, and the noise's rms and low-pass.
#[derive(Clone, Copy, Default)]
struct Dying {
    fall: f64,
    under: f64,
    noise: f64,
    state: f64,
}

impl Dying {
    fn strike(&mut self, peak: f64, noise: f64) {
        self.fall += peak;
        self.noise = self.noise.hypot(noise * peak);
    }

    /// The pressure now, a sample on with T of `time` s.
    fn next(&mut self, time: f64, rate: f64, noise: f64) -> f64 {
        if self.fall.abs() + self.noise < 1e-6 {
            *self = Dying::default();
            return 0.0;
        }
        let step = 1.0 / (time.max(1e-4) * rate);
        let g = gain(CORNER / time.max(1e-4), rate);
        let p = self.fall - self.under + self.noise * lowpass(noise, &mut self.state, g) / g.sqrt();
        let left = (-step).exp();
        self.under = (self.under + self.fall * step) * left;
        self.fall *= left;
        self.noise *= (-step / LASTS).exp();
        p
    }
}

/// What the synthesiser keeps of the blasts from sample to sample.
#[derive(Clone, Copy, Default)]
pub(crate) struct Sounding {
    guns: Dying,
    explosions: Dying,
    /// The way to the next shot, 0 to 1, and the shots so far.
    due: f64,
    shots: u32,
    firing: bool,
    bursts: f64,
}

impl Sounding {
    /// What a call of the synthesiser begins with: an explosion more than
    /// it knew of is heard now. Fewer are another round's.
    pub fn begin(&mut self, now: &Blasts) {
        if now.bursts > self.bursts {
            self.explosions.strike(now.burst.peak, FIRE);
        }
        self.bursts = now.bursts;
        if now.rate > 0.0 && !self.firing {
            self.due = 1.0;
        }
        self.firing = now.rate > 0.0;
    }

    /// Whether there is nothing to hear.
    pub fn silent(&self) -> bool {
        !self.firing && [self.guns, self.explosions].iter().all(|d| d.fall == 0.0 && d.noise == 0.0)
    }

    /// The pressure of a sample, Pa: `key` and `sample` are the noise's.
    pub fn next(&mut self, now: &Blasts, rate: f64, key: u32, sample: u64) -> f64 {
        if self.firing {
            if self.due >= 1.0 {
                self.due -= 1.0;
                self.shots = self.shots.wrapping_add(1);
                self.guns.strike(now.shot.peak * (1.0 + UNLIKE * white(noise::xxh32(key, &[self.shots]), 0)), SHOT);
            }
            self.due += now.rate / rate;
        }
        let hash = noise::xxh32(key, &[sample as u32, (sample >> 32) as u32]);
        self.guns.next(now.shot.time, rate, white(hash, 0)) + self.explosions.next(now.burst.time, rate, white(hash, 1))
    }
}
