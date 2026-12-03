//! Samples of what `model::voices` describes.
//!
//! The synthesiser keeps what a sound must carry from one sample to the
//! next and nothing else: the tones' phases, the filters' states, and the
//! voices as they are now, which follow the voices asked for over a few
//! hundredths of a second (`SMOOTHING`), so that no change of state
//! clicks or zips. The noise is not carried: sample n of a band is a
//! hash of the band's key and n (`noise`, README "Randomness"), so the
//! same voices give the same samples, run after run.

use crate::model::{BANDS, Band, Tone, Voices, WALL};

/// How long the voices take to follow a change, s: the time constant.
pub const SMOOTHING: f64 = 0.02;

/// The highest frequency synthesised, over the sample rate: tones fade
/// out between this and `ALIAS_STOP` rather than fold back.
const ALIAS_START: f64 = 0.42;
const ALIAS_STOP: f64 = 0.47;

/// The noise of the broadband sources, a stream of its own.
const KEY: noise::Key = noise::ENGINE_SOUND.key();

pub struct Synth {
    rate: f64,
    /// Samples made since the start: the noise's clock.
    sample: u64,
    /// The blade-passing tone's and the whine's phase, in cycles.
    phase: f64,
    whine_phase: f64,
    twin_phase: f64,
    firing_phase: f64,
    /// The voices as they are now.
    now: Voices,
    inside: f64,
    /// Each band's high-pass and low-pass state, and the canopy's.
    bands: [[f64; 2]; BANDS],
    /// The canopy's low-pass state for what is heard through it.
    cabin: f64,
    keys: [u32; BANDS],
    follow: f64,
}

/// A first-order low-pass, topology-preserving (Zavalishin, The Art of
/// VA Filter Design, 2012, ch. 3): its gain G for a corner frequency.
fn gain(corner: f64, rate: f64) -> f64 {
    let g = (std::f64::consts::PI * (corner / rate).clamp(1e-6, 0.49)).tan();
    g / (1.0 + g)
}

/// One step of the low-pass with gain `g`, its state `s`.
fn lowpass(x: f64, s: &mut f64, g: f64) -> f64 {
    let v = (x - *s) * g;
    let y = v + *s;
    *s = y + v;
    y
}

/// White noise of unit variance from a hash of the noise key and the sample.
/// Two bands share a hash, each taking half its bits: sample n of the
/// pair `i / 2`'s key, its high half for even `i` and its low for odd.
fn white(hash: u32, i: usize) -> f64 {
    let bits = if i % 2 == 0 { hash >> 16 } else { hash & 0xffff };
    // Uniform on (-1, 1), variance 1/3, in steps of 2^-15 (-96 dB).
    ((bits as f64 + 0.5) / 65_536.0 * 2.0 - 1.0) * 3f64.sqrt()
}

/// The variance of unit white noise after a band's filters: the
/// low-pass's exactly, g / (1 + g) of its gain g = tan(pi f / rate)
/// (the sum of its impulse response's squares), times the share the
/// high-pass at `low` leaves of a first-order low-pass's power, which
/// is f_high / (f_high + f_low) for well-separated corners.
fn band_variance(b: &Band, rate: f64) -> f64 {
    let t = (std::f64::consts::PI * (b.high / rate).clamp(1e-6, 0.49)).tan();
    t / (1.0 + t) * b.high / (b.high + b.low)
}

/// A tone's weight against aliasing.
fn alias(frequency: f64, rate: f64) -> f64 {
    ((ALIAS_STOP - frequency / rate) / (ALIAS_STOP - ALIAS_START)).clamp(0.0, 1.0)
}

impl Synth {
    pub fn new(rate: f64) -> Synth {
        Synth {
            rate,
            sample: 0,
            phase: 0.0,
            whine_phase: 0.0,
            twin_phase: 0.25,
            firing_phase: 0.0,
            now: Voices::default(),
            inside: 0.0,
            bands: [[0.0; 2]; BANDS],
            cabin: 0.0,
            keys: std::array::from_fn(|i| noise::xxh32(KEY.0, &[i as u32])),
            follow: 1.0 - (-1.0 / (SMOOTHING * rate)).exp(),
        }
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// Fills `out` with sound pressure, Pa, heading for `target`.
    pub fn render(&mut self, target: &Voices, out: &mut [f32]) {
        let rate = self.rate;
        let k = self.follow;
        // What the voices head for, with tones past the band taken out.
        let mut aim = *target;
        for (i, (tone, inside)) in aim.harmonics.iter_mut().zip(aim.structure.iter_mut()).enumerate() {
            let w = alias((i + 1) as f64 * target.blade_passing, rate);
            *tone = Tone { cos: tone.cos * w, sin: tone.sin * w };
            *inside = Tone { cos: inside.cos * w, sin: inside.sin * w };
        }
        aim.whine *= alias(target.whine_frequency, rate);
        for (i, tone) in aim.exhaust.iter_mut().enumerate() {
            let w = alias((i + 1) as f64 * target.firing, rate);
            *tone = Tone { cos: tone.cos * w, sin: tone.sin * w };
        }
        let inside = if target.cabin > 0.0 { 1.0 } else { 0.0 };
        // The canopy's corner is held where it was when the listener steps
        // out, so that the fade out of the cabin is a fade.
        if target.cabin > 0.0 {
            aim.cabin = target.cabin;
        } else {
            aim.cabin = self.now.cabin;
        }
        // The filters' corners move once a call (a few milliseconds),
        // their gains after them.
        let follow_block = 1.0 - (1.0 - k).powi(out.len() as i32);
        for (now, aim) in self.now.bands.iter_mut().zip(&aim.bands) {
            if now.high <= 0.0 {
                // A band starting up takes its corners at once.
                now.low = aim.low;
                now.high = aim.high;
            }
            if aim.high > 0.0 {
                now.low += follow_block * (aim.low - now.low);
                now.high += follow_block * (aim.high - now.high);
            }
        }
        if self.now.cabin <= 0.0 {
            self.now.cabin = aim.cabin;
        }
        self.now.cabin += follow_block * (aim.cabin - self.now.cabin);
        let lows: [f64; BANDS] = std::array::from_fn(|i| gain(self.now.bands[i].low.max(1.0), rate));
        let highs: [f64; BANDS] = std::array::from_fn(|i| gain(self.now.bands[i].high.max(1.0), rate));
        let norms: [f64; BANDS] = std::array::from_fn(|i| {
            let b = &self.now.bands[i];
            if b.high > 0.0 { 1.0 / band_variance(b, rate).sqrt() } else { 0.0 }
        });
        let cabin_gain = gain(self.now.cabin.max(1.0), rate);
        let audible = |t: &Tone| t.cos.abs() + t.sin.abs() > 1e-9;
        let firing = aim.exhaust.iter().any(audible) || self.now.exhaust.iter().any(audible);

        for o in out.iter_mut() {
            let now = &mut self.now;
            now.blade_passing += k * (aim.blade_passing - now.blade_passing);
            now.whine_frequency += k * (aim.whine_frequency - now.whine_frequency);
            now.whine += k * (aim.whine - now.whine);
            self.inside += k * (inside - self.inside);

            // The propeller's harmonics: cos and sin of m phi by rotation.
            self.phase = (self.phase + now.blade_passing / rate).fract();
            let (s1, c1) = (std::f64::consts::TAU * self.phase).sin_cos();
            let (mut c, mut s) = (1.0, 0.0);
            let mut p = 0.0;
            let mut structure = 0.0;
            for ((tone, aim), (inside, aim_inside)) in
                now.harmonics.iter_mut().zip(&aim.harmonics).zip(now.structure.iter_mut().zip(&aim.structure))
            {
                (c, s) = (c * c1 - s * s1, s * c1 + c * s1);
                tone.cos += k * (aim.cos - tone.cos);
                tone.sin += k * (aim.sin - tone.sin);
                p += tone.cos * c + tone.sin * s;
                inside.cos += k * (aim_inside.cos - inside.cos);
                inside.sin += k * (aim_inside.sin - inside.sin);
                structure += inside.cos * c + inside.sin * s;
            }

            self.whine_phase = (self.whine_phase + now.whine_frequency / rate).fract();
            p += now.whine * (std::f64::consts::TAU * self.whine_phase).sin();

            if aim.twin_detune != 0.0 {
                let frequency = now.whine_frequency * (1.0 + aim.twin_detune);
                self.twin_phase = (self.twin_phase + frequency / rate).fract();
                p += now.whine * alias(frequency, rate) * (std::f64::consts::TAU * self.twin_phase).sin();
            }

            // A piston engine's exhaust, at its firing frequency (nothing
            // to do for an engine without, nor once it has died away).
            if firing {
                now.firing += k * (aim.firing - now.firing);
                self.firing_phase = (self.firing_phase + now.firing / rate).fract();
                let (f1, g1) = (std::f64::consts::TAU * self.firing_phase).sin_cos();
                let (mut fc, mut fs) = (1.0, 0.0);
                for (tone, aim) in now.exhaust.iter_mut().zip(&aim.exhaust) {
                    (fc, fs) = (fc * g1 - fs * f1, fs * g1 + fc * f1);
                    tone.cos += k * (aim.cos - tone.cos);
                    tone.sin += k * (aim.sin - tone.sin);
                    p += tone.cos * fc + tone.sin * fs;
                }
            }

            let mut wall = 0.0;
            let mut hashes = [0u32; BANDS.div_ceil(2)];
            for (pair, h) in hashes.iter_mut().enumerate() {
                if norms[2 * pair] != 0.0 || norms.get(2 * pair + 1).is_some_and(|n| *n != 0.0) {
                    *h = noise::xxh32(self.keys[pair], &[self.sample as u32, (self.sample >> 32) as u32]);
                }
            }
            for i in 0..BANDS {
                let band = &mut now.bands[i];
                band.rms += k * (aim.bands[i].rms - band.rms);
                if norms[i] == 0.0 {
                    continue;
                }
                let x = white(hashes[i / 2], i);
                let state = &mut self.bands[i];
                let high_passed = if band.low > 0.0 { x - lowpass(x, &mut state[0], lows[i]) } else { x };
                let y = band.rms * norms[i] * lowpass(high_passed, &mut state[1], highs[i]);
                if i == WALL { wall += y } else { p += y }
            }

            let through = lowpass(p, &mut self.cabin, cabin_gain);
            // The wall's pressure reaches the cockpit by the cabin's own
            // paths (`Cabin::wall`), with its own spectrum: not through the
            // canopy's mass law.
            *o = (p + self.inside * (through - p) + wall + structure) as f32;
            self.sample += 1;
        }
    }
}

/// Where the output's full scale is, Pa: a sound pressure of this
/// amplitude is a sample of 1 at volume 1. 130 dB re 20 uPa rms is
/// 63 Pa rms, 89 Pa amplitude; the loudest the aircraft makes at a
/// camera, full power heard beside the propeller, is about there.
pub const FULL_SCALE: f64 = 89.0;

/// From where a sample is limited, and to what: below `KNEE` samples
/// pass as they are; above it they bend smoothly towards `CEILING`.
const KNEE: f64 = 0.7;
const CEILING: f64 = 0.98;

/// The limiter: a soft knee, continuous in value and slope.
pub fn limit(x: f64) -> f64 {
    let a = x.abs();
    if a <= KNEE {
        return x;
    }
    let room = CEILING - KNEE;
    (KNEE + room * ((a - KNEE) / room).tanh()).copysign(x)
}

/// The bottom of hearing, Hz: the output is high-passed here (first
/// order), so that the pressure below it, which no one hears as sound
/// and few speakers make, takes none of the output's room.
pub const LOWEST: f64 = 20.0;

/// Sound pressure to output: high-passed at `LOWEST`, scaled by the
/// volume over `FULL_SCALE`, the volume followed over `SMOOTHING` so that
/// muting does not click, and limited.
pub struct Volume {
    now: f64,
    follow: f64,
    gain: f64,
    state: f64,
}

impl Volume {
    pub fn new(rate: f64) -> Volume {
        Volume { now: 0.0, follow: 1.0 - (-1.0 / (SMOOTHING * rate)).exp(), gain: gain(LOWEST, rate), state: 0.0 }
    }

    /// Makes output of `out` (Pa), heading for `volume`.
    pub fn apply(&mut self, out: &mut [f32], volume: f64) {
        for o in out.iter_mut() {
            self.now += self.follow * (volume - self.now);
            let x = *o as f64;
            let heard = x - lowpass(x, &mut self.state, self.gain);
            *o = limit(heard * self.now / FULL_SCALE) as f32;
        }
    }
}
