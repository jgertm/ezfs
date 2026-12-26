//! Samples of what `model::voices` describes.
//!
//! The synthesiser keeps what a sound must carry from one sample to the
//! next and nothing else: the tones' phases, the filters' states, and the
//! voices as they are now, which follow the voices asked for over a few
//! hundredths of a second (`SMOOTHING`), so that no change of state
//! clicks or zips. The noise is not carried: sample n of a band is a
//! hash of the band's key and n (`noise`, README "Randomness"), so the
//! same voices give the same samples, run after run.

use crate::blasts::{OTHERS, Sounding};
use crate::exhaust::ORDERS;
use crate::ground::Return;
use crate::rotor::{ROTORS, blow};
use crate::model::{self, BANDS, Band, CORE, HISS, JET, RAIN, RESONANCES, SHOCK, Tone, Voices, WALL, WHINES};

/// How long the voices take to follow a change, s: the time constant.
pub const SMOOTHING: f64 = 0.02;

/// The highest frequency synthesised, over the sample rate: tones fade
/// out between this and `ALIAS_STOP` rather than fold back.
const ALIAS_START: f64 = 0.42;
const ALIAS_STOP: f64 = 0.47;

/// The gas generator's shaft's tone and its harmonics, over the first: a
/// recording from the PC-21's cockpit at idle (HW9tHEIUWrA, 4.6 s).
pub const SHAFT_HARMONICS: [f64; 4] = [1.0, 0.6, 0.35, 0.16];

/// How far each order of a piston engine's cycle wanders from its mean, in
/// phase with it and across it, rms over the mean, and how long it takes to,
/// s. With it the strongest orders' levels vary by 1 to 3 dB, as in
/// recordings from the F4U's and the 172's cockpits.
const WANDER: f64 = 0.25;
const WANDERING: f64 = 0.2;

/// How far each of the propeller's harmonics wanders likewise where it draws
/// its air from rest (`Voices::gusty`): in recordings of the PC-21 at idle
/// half of a harmonic's power or more is beside its tone. And how many blades
/// cut one eddy, an estimate.
const GUSTS: f64 = 0.7;
const EDDY: f64 = 5.0;

/// How far one cycle's pulses come early or late, rms, in cycles: burning
/// is not alike from one cycle to the next. It leaves the low orders tones
/// and spreads the high ones into noise. An estimate, fitted likewise.
const TIMING: f64 = 0.003;

/// The engine's structure as its valves' strikes ring it, Hz, and how
/// sharply: estimates, to spread the clatter evenly over the 0.8 to 5 kHz it
/// has in recordings from the F4U's cockpit. Sharper, they colour the hiss.
const RINGS: [f64; 3] = [1000.0, 1900.0, 3600.0];
const RING_Q: f64 = 1.0;

/// A valve seats over a tenth of a millisecond or so, not at once: its blow
/// is weaker above this, Hz. An estimate: sharper, it would buzz above 5 kHz,
/// which the recordings do not.
const CONTACT: f64 = 1500.0;

/// How the valves' strikes differ: from one valve to the next, always (as an
/// exponent), and from one cycle to the next, in strength and in time (in
/// cycles). In those recordings the clatter is
/// at whole orders of the cycle up to the 120th, which strikes at uneven
/// times would not be, and its envelope repeats from cycle to cycle.
const UNLIKE: f64 = 0.4;
/// And how much harder in one half of the cycle than in the other, likewise:
/// so it is in one of them (pnaWdO4lsyQ).
const UNEVEN: f64 = 0.4;
const STRENGTH: f64 = 0.25;
const PROMPT: f64 = 0.0017;

/// The horn of a Robinson with a slow rotor: its first harmonic, Hz, and the
/// amplitudes of the first seven. From two recordings in the cockpit, of an R22
/// (5mzJBUV-tXg, 55 to 59 s and 79 to 83 s) and an R44 (Xip9GtCBi-k, 24 s),
/// whose cabins and cameras change the levels: a mean.
const HORN: f64 = 824.7;
const HORN_HARMONICS: [f64; 7] = [0.14, 0.6, 0.7, 0.13, 0.5, 0.1, 0.02];

/// How far each of a helicopter's rotors' harmonics wanders, rms over the
/// mean, and over how many blade passings: the air that a blade meets is never
/// the same twice. In recordings of the R22 the harmonics of the tail rotor
/// above the second hardly stand out of the noise about them.
const BUFFETS: f64 = 0.6;
const BUFFET: f64 = 3.0;

/// The noise of the broadband sources, a stream of its own.
const KEY: noise::Key = noise::ENGINE_SOUND.key();
/// Its parts after those of the bands, which share one between two: a new
/// band leaves the other sounds as they were.
const PULSES: u32 = 5;
const _: () = assert!(BANDS.div_ceil(2) <= PULSES as usize);

pub struct Synth {
    rate: f64,
    /// Samples made since the start: the noise's clock.
    sample: u64,
    /// The blade-passing tone's phase and the whines', in cycles.
    phase: f64,
    /// The blades that have passed since the start.
    passes: u64,
    whine_phases: [f64; WHINES],
    /// The band-passes of the engines' haze and roars (`Voices::rings`), and
    /// the noise of each two.
    roar: [[f64; 2]; model::RINGS],
    roar_noise: [u32; model::RINGS.div_ceil(2)],
    buzz: crate::fan::Turn,
    buzz_key: u32,
    shaft_phase: f64,
    /// The piston engine's cycle's phase, and the cycles since the start.
    cycle_phase: f64,
    cycles: u64,
    /// The voices as they are now.
    now: Voices,
    inside: f64,
    /// Each band's high-pass and low-passes' states, and the canopy's.
    bands: [[f64; 3]; BANDS],
    /// The canopy's low-pass state for what is heard through it.
    cabin: f64,
    /// The cabin's resonances, kept for the fade out of it, and their states.
    resonances: [[f64; 3]; RESONANCES],
    room: [[f64; 2]; RESONANCES],
    /// The valve whose turn it is, counted from the start, when in its turn
    /// it strikes and how hard, and the structure's ringing.
    turn: u64,
    due: f64,
    strike: f64,
    contact: f64,
    rings: [[f64; 2]; RINGS.len()],
    keys: [u32; BANDS],
    pulses: u32,
    valves: u32,
    gusts: u32,
    blasts: Sounding,
    blast_noise: u32,
    /// Other guns, by `Blasts::others`. On the heap: they are large for a stack.
    others: Vec<Sounding>,
    other_noise: [u32; OTHERS],
    /// A helicopter's rotors: their phases, in passings, the passings since the
    /// start, their hiss's filters and noise.
    beats: [(f64, u64); ROTORS],
    hisses: [[f64; 3]; ROTORS],
    beat_noise: u32,
    horn_phase: f64,
    ground: Return,
    follow: f64,
    /// How much of the sound is gone (`Blasts::hush`).
    hushed: f64,
}

/// A first-order low-pass, topology-preserving (Zavalishin, The Art of
/// VA Filter Design, 2012, ch. 3): its gain G for a corner frequency.
pub(crate) fn gain(corner: f64, rate: f64) -> f64 {
    let g = (std::f64::consts::PI * (corner / rate).clamp(1e-6, 0.49)).tan();
    g / (1.0 + g)
}

/// One step of the low-pass with gain `g`, its state `s`.
pub(crate) fn lowpass(x: f64, s: &mut f64, g: f64) -> f64 {
    let v = (x - *s) * g;
    let y = v + *s;
    *s = y + v;
    y
}

/// White noise of unit variance from a hash of the noise key and the sample.
/// Two bands share a hash, each taking half its bits: sample n of the
/// pair `i / 2`'s key, its high half for even `i` and its low for odd.
pub(crate) fn white(hash: u32, i: usize) -> f64 {
    let bits = if i % 2 == 0 { hash >> 16 } else { hash & 0xffff };
    // Uniform on (-1, 1), variance 1/3, in steps of 2^-15 (-96 dB).
    ((bits as f64 + 0.5) / 65_536.0 * 2.0 - 1.0) * 3f64.sqrt()
}

/// A smooth random value of unit variance at each whole `t`, from the one to
/// the next between: the `part`th of its kind.
pub(crate) fn now_and_next(key: u32, t: f64, part: u32) -> f64 {
    let n = t as u64;
    let at = |n: u64| white(noise::xxh32(key, &[n as u32, (n >> 32) as u32, part]), 0);
    let t = t.fract();
    let (a, b) = (at(n), at(n + 1));
    a + t * t * (3.0 - 2.0 * t) * (b - a)
}

/// A tone by so much in phase with itself and so much a quarter turn from it.
fn turned(along: f64, across: f64) -> impl Fn(&Tone) -> Tone {
    move |t| Tone { cos: t.cos * along - t.sin * across, sin: t.sin * along + t.cos * across }
}

/// One step of a two-pole band-pass of unit gain at its peak, g = tan(pi f /
/// rate), and of sharpness `q` (Zavalishin, ch. 4), its state `s`.
fn bandpass(x: f64, s: &mut [f64; 2], g: f64, q: f64) -> f64 {
    let k = 1.0 / q;
    let v1 = (s[0] + g * (x - s[1])) / (1.0 + g * (g + k));
    let v2 = s[1] + g * v1;
    *s = [2.0 * v1 - s[0], 2.0 * v2 - s[1]];
    k * v1
}

/// One step of a bell: `x` and `more` of its band-pass, of damping `k`
/// (Zavalishin, ch. 10).
fn bell(x: f64, s: &mut [f64; 2], [g, k, more]: [f64; 3]) -> f64 {
    let v1 = (s[0] + g * (x - s[1])) / (1.0 + g * (g + k));
    let v2 = s[1] + g * v1;
    *s = [2.0 * v1 - s[0], 2.0 * v2 - s[1]];
    x + more * v1
}

/// How hard valve `i` of `valves` always strikes, over the mean, and which
/// way.
fn valve(key: u32, i: u64, valves: f64) -> f64 {
    let h = noise::xxh32(key, &[i as u32]);
    (UNLIKE * white(h, 0) + UNEVEN * (std::f64::consts::TAU * i as f64 / valves).cos()).exp() * if h & 1 == 0 { 1.0 } else { -1.0 }
}

/// The variance of unit white noise after a band's filters: the
/// low-pass's exactly, g / (1 + g) of its gain g = tan(pi f / rate)
/// (the sum of its impulse response's squares), times the share the
/// high-pass at `low` leaves of a first-order low-pass's power, which
/// is f_high / (f_high + f_low) for well-separated corners, times the
/// share a second low-pass at `end` leaves of both, in the same tangents.
fn band_variance(b: &Band, rate: f64) -> f64 {
    let tangent = |f: f64| (std::f64::consts::PI * (f / rate).clamp(1e-6, 0.49)).tan();
    let t = tangent(b.high);
    let end = if b.end > 0.0 {
        let e = tangent(b.end);
        e / (t + e) * (1.0 + t + e) / (1.0 + e) * b.end / (b.low + b.end)
    } else {
        1.0
    };
    t / (1.0 + t) * b.high / (b.high + b.low) * end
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
            passes: 0,
            whine_phases: [0.0; WHINES],
            roar: [[0.0; 2]; model::RINGS],
            roar_noise: std::array::from_fn(|i| noise::xxh32(KEY.0, &[PULSES + 4 + i as u32])),
            buzz: crate::fan::Turn::new(),
            buzz_key: noise::xxh32(KEY.0, &[PULSES + 5 + model::RINGS.div_ceil(2) as u32]),
            shaft_phase: 0.0,
            cycle_phase: 0.0,
            cycles: 0,
            now: Voices::default(),
            inside: 0.0,
            bands: [[0.0; 3]; BANDS],
            cabin: 0.0,
            resonances: [[0.0; 3]; RESONANCES],
            room: [[0.0; 2]; RESONANCES],
            turn: u64::MAX,
            due: 0.0,
            strike: 0.0,
            contact: 0.0,
            rings: [[0.0; 2]; RINGS.len()],
            keys: std::array::from_fn(|i| noise::xxh32(KEY.0, &[i as u32])),
            pulses: noise::xxh32(KEY.0, &[PULSES]),
            valves: noise::xxh32(KEY.0, &[PULSES + 1]),
            gusts: noise::xxh32(KEY.0, &[PULSES + 2]),
            blasts: Sounding::default(),
            others: (0..OTHERS).map(|_| Sounding::default()).collect(),
            other_noise: [2, 1, 3].map(|n| noise::xxh32(KEY.0, &[PULSES + 3, n])),
            blast_noise: noise::xxh32(KEY.0, &[PULSES + 3]),
            ground: Return::new(rate, noise::xxh32(KEY.0, &[PULSES + 4 + model::RINGS.div_ceil(2) as u32])),
            beats: [(0.0, 0); ROTORS],
            hisses: [[0.0; 3]; ROTORS],
            beat_noise: noise::xxh32(KEY.0, &[PULSES + 6 + model::RINGS.div_ceil(2) as u32]),
            horn_phase: 0.0,
            follow: 1.0 - (-1.0 / (SMOOTHING * rate)).exp(),
            hushed: 0.0,
        }
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// Fills `out` with sound pressure, Pa, heading for `target`.
    pub fn render(&mut self, target: &Voices, out: &mut [f32]) {
        self.render_in(target, &[], out);
    }

    /// The same with another sound in the air outside, Pa, a sample for
    /// each of `out`, or none.
    pub fn render_in(&mut self, target: &Voices, outside: &[f32], out: &mut [f32]) {
        let rate = self.rate;
        let k = self.follow;
        // What the voices head for, with tones past the band taken out.
        let mut aim = *target;
        for (i, (tone, inside)) in aim.harmonics.iter_mut().zip(aim.structure.iter_mut()).enumerate() {
            let w = alias((i + 1) as f64 * target.blade_passing, rate);
            let depth = GUSTS * target.gusty;
            let t = (self.passes as f64 + self.phase) / EDDY;
            let at = |part: u32| depth * now_and_next(self.gusts, t, 2 * i as u32 + part);
            let w = w / (1.0 + 2.0 * depth * depth).sqrt();
            let turn = turned((1.0 + at(0)) * w, at(1) * w);
            *tone = turn(tone);
            *inside = turn(inside);
        }
        for tone in &mut aim.whines {
            tone.level *= alias(tone.frequency, rate);
        }
        for ring in &mut aim.rings {
            ring.level *= alias(ring.frequency, rate);
        }
        aim.shaft *= alias(SHAFT_HARMONICS.len() as f64 * target.shaft_frequency, rate);
        for (i, tone) in aim.exhaust.0.iter_mut().enumerate() {
            let w = alias((i + 1) as f64 * target.cycle, rate);
            // Its wandering at this call, a few milliseconds long.
            let at = |part: u32| {
                let t = self.sample as f64 / (WANDERING * rate);
                now_and_next(self.pulses, t, 1 + 2 * i as u32 + part) * WANDER * target.unsteady
            };
            let w = w / (1.0 + 2.0 * (WANDER * target.unsteady).powi(2)).sqrt();
            *tone = turned((1.0 + at(0)) * w, at(1) * w)(tone);
        }
        let mut beating = [false; ROTORS];
        for (r, (aim, now)) in aim.rotors.iter_mut().zip(&mut self.now.rotors).enumerate() {
            beating[r] = aim.passing > 0.0 || now.hiss.rms > 1e-9;
            if aim.passing <= 0.0 {
                // One that is gone dies away as it was.
                *aim = crate::rotor::Beat { harmonics: [Tone::default(); crate::rotor::HARMONICS], hiss: Band { rms: 0.0, ..now.hiss }, ..*now };
                continue;
            }
            let (phase, passes) = self.beats[r];
            let t = (passes as f64 + phase) / BUFFET;
            let even = 1.0 / (1.0 + 2.0 * BUFFETS * BUFFETS).sqrt();
            for (i, tone) in aim.harmonics.iter_mut().enumerate() {
                let w = alias((i + 1) as f64 * aim.passing, rate) * even;
                let at = |part: u32| BUFFETS * now_and_next(self.beat_noise, t, (4 * i + 2 * r) as u32 + part);
                *tone = turned((1.0 + at(0)) * w, at(1) * w)(tone);
            }
            now.hiss = Band { rms: now.hiss.rms, ..aim.hiss };
            (now.blows, now.inside) = (aim.blows, aim.inside);
        }
        let hiss_gains = self.now.rotors.map(|b| [b.hiss.low, b.hiss.high, b.hiss.end].map(|f| gain(f.max(1.0), rate)));
        let hiss_norms = self.now.rotors.map(|b| if b.hiss.high > 0.0 { 1.0 / band_variance(&b.hiss, rate).sqrt() } else { 0.0 });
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
                now.end = aim.end;
            }
            if aim.high > 0.0 {
                now.low += follow_block * (aim.low - now.low);
                now.high += follow_block * (aim.high - now.high);
                now.end += follow_block * (aim.end - now.end);
            }
        }
        if self.now.cabin <= 0.0 {
            self.now.cabin = aim.cabin;
        }
        self.now.cabin += follow_block * (aim.cabin - self.now.cabin);
        let lows: [f64; BANDS] = std::array::from_fn(|i| gain(self.now.bands[i].low.max(1.0), rate));
        let highs: [f64; BANDS] = std::array::from_fn(|i| gain(self.now.bands[i].high.max(1.0), rate));
        let ends: [f64; BANDS] = std::array::from_fn(|i| gain(self.now.bands[i].end, rate));
        let norms: [f64; BANDS] = std::array::from_fn(|i| {
            let b = &self.now.bands[i];
            if b.high > 0.0 { 1.0 / band_variance(b, rate).sqrt() } else { 0.0 }
        });
        let cabin_gain = gain(self.now.cabin.max(1.0), rate);
        if target.cabin > 0.0 {
            self.resonances = target.resonances;
        }
        let bells = self.resonances.map(|[f, db, q]| {
            if db == 0.0 {
                return [0.0; 3];
            }
            let a = 10f64.powf(db / 40.0);
            let k = 1.0 / (q * a);
            [(std::f64::consts::PI * (f / rate).min(0.49)).tan(), k, k * (a * a - 1.0)]
        });
        // What a strike must be for the clatter asked for: of n strikes a
        // sample, a band-pass of noise bandwidth pi f / 2 Q leaves
        // n pi f / (Q rate) of their mean square.
        let valves = 2.0 * target.cylinders;
        let ring_gains = RINGS.map(|f| (std::f64::consts::PI * (f / rate).min(0.49)).tan());
        let hardness = if target.clatter > 0.0 && target.cycle > 0.0 {
            let square = (0..valves as u64).map(|i| valve(self.valves, i, valves).powi(2)).sum::<f64>() / valves * (1.0 + STRENGTH * STRENGTH);
            target.clatter / (square * valves * target.cycle / rate * RINGS.len() as f64).sqrt()
        } else {
            0.0
        };
        let ring_levels = RINGS.map(|f| (RING_Q * rate / (std::f64::consts::PI * f)).sqrt() * (f / CONTACT).hypot(1.0));
        let contact_gain = gain(CONTACT, rate);
        let audible = |t: &Tone| t.cos.abs() + t.sin.abs() > 1e-9;
        let firing = aim.exhaust.0.iter().any(audible) || self.now.exhaust.0.iter().any(audible);

        // The haze follows its tones at once, and noise through a band-pass
        // keeps pi f / (Q rate) of its mean square.
        let roaring: [bool; model::RINGS] = std::array::from_fn(|i| aim.rings[i].level.max(self.now.rings[i].level) > 1e-9);
        for (now, aim) in self.now.rings.iter_mut().zip(&aim.rings).filter(|(_, aim)| aim.level > 0.0) {
            (now.frequency, now.q) = (aim.frequency, aim.q);
        }
        let roar_gains = self.now.rings.map(|r| (std::f64::consts::PI * (r.frequency / rate).min(0.49)).tan());
        let roar_levels = self.now.rings.map(|r| (r.q * rate / (std::f64::consts::PI * r.frequency.max(1.0))).sqrt());

        let buzzing = self.buzz.begin(&target.buzz, self.buzz_key, rate, ALIAS_START);
        self.blasts.begin(&target.blasts, rate, self.blast_noise);
        let quiet = self.blasts.silent();
        let others = target.blasts.others();
        for ((sounding, blasts), &key) in self.others.iter_mut().zip(&others).zip(&self.other_noise) {
            sounding.begin(blasts, rate, key);
        }
        let peace: [bool; OTHERS] = std::array::from_fn(|i| self.others[i].silent());
        let returns = self.ground.begin(&target.ground);

        let aim_swells = aim.swells;
        // The flow's rms, in units of an order's pressure over its number.
        let flow_rms = aim.exhaust.0.iter().enumerate().map(|(i, t)| (t.amplitude() / (i + 1) as f64).powi(2) / 2.0).sum::<f64>().sqrt().max(1e-9);

        for (n, o) in out.iter_mut().enumerate() {
            let now = &mut self.now;
            now.blade_passing += k * (aim.blade_passing - now.blade_passing);
            now.shaft_frequency += k * (aim.shaft_frequency - now.shaft_frequency);
            now.shaft += k * (aim.shaft - now.shaft);
            now.engine += k * (aim.engine - now.engine);
            self.inside += k * (inside - self.inside);

            // The propeller's harmonics: cos and sin of m phi by rotation.
            self.phase += now.blade_passing / rate;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
                self.passes += 1;
            }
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

            // A helicopter's rotors, and what of their hiss comes in by the gaps.
            let mut gaps = 0.0;
            if beating != [false; ROTORS] {
                let h = noise::xxh32(self.beat_noise, &[self.sample as u32, (self.sample >> 32) as u32, u32::MAX]);
                for r in (0..ROTORS).filter(|r| beating[*r]) {
                    let (now, aim) = (&mut now.rotors[r], &aim.rotors[r]);
                    now.passing += if now.passing > 0.0 { k * (aim.passing - now.passing) } else { aim.passing };
                    let (phase, passes) = &mut self.beats[r];
                    *phase += now.passing / rate;
                    if *phase >= 1.0 {
                        *phase -= 1.0;
                        *passes += 1;
                    }
                    let turn = std::f64::consts::TAU * *phase;
                    let (s1, c1) = turn.sin_cos();
                    let (mut c, mut s) = (1.0, 0.0);
                    for (tone, aim) in now.harmonics.iter_mut().zip(&aim.harmonics) {
                        (c, s) = (c * c1 - s * s1, s * c1 + c * s1);
                        tone.cos += k * (aim.cos - tone.cos);
                        tone.sin += k * (aim.sin - tone.sin);
                        p += tone.cos * c + tone.sin * s;
                    }
                    now.hiss.rms += k * (aim.hiss.rms - now.hiss.rms);
                    let ([low, high, end], state) = (hiss_gains[r], &mut self.hisses[r]);
                    let x = white(h, r);
                    let x = x - lowpass(x, &mut state[0], low);
                    let x = lowpass(lowpass(x, &mut state[1], high), &mut state[2], end);
                    let hiss = now.hiss.rms * hiss_norms[r] * blow(now, *phase) * x;
                    p += hiss;
                    gaps += now.inside * hiss;
                }
            }
            now.horn += k * (aim.horn - now.horn);
            let mut horn = 0.0;
            if now.horn > 1e-9 {
                self.horn_phase = (self.horn_phase + HORN / rate).fract();
                for (i, level) in HORN_HARMONICS.iter().enumerate() {
                    horn += now.horn * std::f64::consts::SQRT_2 * level * (std::f64::consts::TAU * (i + 1) as f64 * self.horn_phase).sin();
                }
            }

            // The engine's own sound, apart: the structure carries it in.
            let mut e = 0.0;
            for ((tone, aim), phase) in now.whines.iter_mut().zip(&aim.whines).zip(&mut self.whine_phases) {
                tone.frequency += k * (aim.frequency - tone.frequency);
                tone.level += k * (aim.level - tone.level);
                *phase = (*phase + tone.frequency / rate).fract();
                if tone.level > 1e-9 {
                    e += tone.level * (std::f64::consts::TAU * *phase).sin();
                }
            }
            for (pair, key) in self.roar_noise.iter().enumerate() {
                let pair = 2 * pair..(2 * pair + 2).min(model::RINGS);
                if !roaring[pair.clone()].contains(&true) {
                    continue;
                }
                let h = noise::xxh32(*key, &[self.sample as u32, (self.sample >> 32) as u32]);
                for i in pair.filter(|i| roaring[*i]) {
                    let ring = &mut now.rings[i];
                    ring.level += k * (aim.rings[i].level - ring.level);
                    e += ring.level * roar_levels[i] * bandpass(white(h, i), &mut self.roar[i], roar_gains[i], ring.q);
                }
            }
            if buzzing {
                e += self.buzz.next(&target.buzz, rate, k);
            }
            let mut shaft = 0.0;
            if now.shaft > 1e-9 {
                self.shaft_phase = (self.shaft_phase + now.shaft_frequency / rate).fract();
                for (i, level) in SHAFT_HARMONICS.iter().enumerate() {
                    shaft += now.shaft * level * (std::f64::consts::TAU * (i + 1) as f64 * self.shaft_phase).sin();
                }
            }

            // A piston engine's exhaust, at the orders of its cycle (nothing
            // to do for an engine without, nor once it has died away).
            let mut swell = 1.0;
            if firing {
                now.cycle += k * (aim.cycle - now.cycle);
                // Held while an engine that is no longer there dies away.
                if aim.cylinders > 0.0 {
                    now.cylinders = aim.cylinders;
                }
                now.roughness += k * (aim.roughness - now.roughness);
                self.cycle_phase += now.cycle / rate;
                if self.cycle_phase >= 1.0 {
                    self.cycle_phase -= 1.0;
                    self.cycles += 1;
                }
                // How this pulse came out, and when this cycle's did.
                let cycle = self.cycles as f64 + self.cycle_phase;
                let size = (1.0 + now.roughness * now_and_next(self.pulses, cycle * now.cylinders, 0)).max(0.0);
                let late = TIMING * aim.unsteady * now_and_next(self.pulses, cycle, 1 + 2 * ORDERS as u32);
                let (f1, g1) = (std::f64::consts::TAU * (self.cycle_phase + late)).sin_cos();
                let (mut fc, mut fs) = (1.0, 0.0);
                let (mut orders, mut flow, mut swells) = (0.0, 0.0, 0.0);
                for (i, (tone, aim)) in now.exhaust.0.iter_mut().zip(&aim.exhaust.0).enumerate() {
                    (fc, fs) = (fc * g1 - fs * f1, fs * g1 + fc * f1);
                    tone.cos += k * (aim.cos - tone.cos);
                    tone.sin += k * (aim.sin - tone.sin);
                    orders += tone.cos * fc + tone.sin * fs;
                    // The pressure's integral.
                    flow += (tone.cos * fs - tone.sin * fc) / (i + 1) as f64;
                    if let Some(tone) = now.swells.get_mut(i) {
                        tone.cos += k * (aim_swells[i].cos - tone.cos);
                        tone.sin += k * (aim_swells[i].sin - tone.sin);
                        swells += tone.cos * fc + tone.sin * fs;
                    }
                }
                e += size * orders;
                now.pulsing += k * (aim.pulsing - now.pulsing);
                swell = (1.0 + now.pulsing * (flow / flow_rms).clamp(-3.0, 3.0) + swells).max(0.0);

                // The valves, each in its turn.
                let turns = cycle * now.cylinders * 2.0;
                let turn = turns as u64;
                if turn != self.turn {
                    self.turn = turn;
                    let i = turn % (now.cylinders * 2.0).max(1.0) as u64;
                    let own = noise::xxh32(self.valves, &[i as u32, 1]);
                    let once = noise::xxh32(self.valves, &[turn as u32, (turn >> 32) as u32, 2]);
                    self.due = 0.5 + 0.2 * white(own, 0) + PROMPT * now.cylinders * 2.0 * white(once, 0);
                    self.strike = valve(self.valves, i, now.cylinders * 2.0) * (1.0 + STRENGTH * white(once, 1));
                }
                let mut blow = 0.0;
                if self.strike != 0.0 && turns.fract() >= self.due {
                    blow = self.strike * hardness;
                    self.strike = 0.0;
                }
                let blow = lowpass(blow, &mut self.contact, contact_gain);
                for ((state, g), level) in self.rings.iter_mut().zip(ring_gains).zip(ring_levels) {
                    e += level * bandpass(blow, state, g, RING_Q);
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
                let mut y = band.rms * norms[i] * lowpass(high_passed, &mut state[1], highs[i]);
                if band.end > 0.0 {
                    y = lowpass(y, &mut state[2], ends[i]);
                }
                match i {
                    WALL | RAIN => wall += y,
                    CORE if firing => e += swell * y,
                    CORE => e += y,
                    JET | HISS | SHOCK => e += y,
                    _ => p += y,
                }
            }
            p += e;
            self.ground.keep(p, self.sample);
            let back = if returns { self.ground.next(&target.ground, self.sample, k) } else { 0.0 };
            let (mut shaken, mut knell) = (0.0, 0.0);
            if !quiet {
                let (outside, inside, low) = self.blasts.next(&target.blasts, rate, self.blast_noise, self.sample);
                p += outside;
                (shaken, knell) = (inside, low);
            }
            for i in (0..OTHERS).filter(|&i| !peace[i]) {
                let (outside, inside, _) = self.others[i].next(&others[i], rate, self.other_noise[i], self.sample);
                p += outside;
                shaken += inside;
            }

            p += outside.get(n).map_or(0.0, |&x| f64::from(x));

            let through = lowpass(p, &mut self.cabin, cabin_gain);
            // The wall's pressure reaches the cockpit by the cabin's own
            // paths (`Cabin::wall`), with its own spectrum: not through the
            // canopy's mass law.
            let mut y = p + self.inside * (through - p) + now.engine * e + wall + structure + shaft + horn + back + self.inside * (shaken + gaps);
            for (state, b) in self.room.iter_mut().zip(bells).filter(|(_, b)| b[0] > 0.0) {
                y += self.inside * (bell(y, state, b) - y);
            }
            self.hushed += k * (target.blasts.hush - self.hushed);
            y *= 1.0 - self.hushed;
            if self.hushed > 1e-3 && target.blasts.knell > 0.0 {
                // A bang far over the output's room would be as loud as
                // before: what is left of the world has as much less room.
                let room = target.blasts.knell / crate::blasts::KNELL_PEAK * (1.0 - self.hushed) / self.hushed;
                y = room * limit(y / room);
            }
            *o = (y + knell) as f32;
            self.sample += 1;
        }
        if quiet {
            self.blasts.pass(out.len() as f64 / rate);
        }
        for (sounding, _) in self.others.iter_mut().zip(peace).filter(|(_, peace)| *peace) {
            sounding.pass(out.len() as f64 / rate);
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
///
/// At a change of view the volume steps one way and the pressure the
/// other, and the voices follow the pressure over `SMOOTHING` too: the
/// louder of the two gains would meet the louder pressure, a thump. So a
/// volume that steps down is followed over `CUT`, and one that steps up
/// waits `WAIT` for the voices.
pub struct Volume {
    now: f64,
    /// The volume last headed for, and how many samples it still waits.
    heads: f64,
    waits: usize,
    rate: f64,
    follow: f64,
    cut: f64,
    gain: f64,
    state: f64,
}

/// How a change of view is followed, s: the volume's time constant down,
/// a tenth of the voices', and its wait up, three of theirs. A volume
/// that changes by `STEP` or less, as a factor, is no change of view.
const CUT: f64 = SMOOTHING / 10.0;
const WAIT: f64 = 3.0 * SMOOTHING;
const STEP: f64 = 1.12;

impl Volume {
    pub fn new(rate: f64) -> Volume {
        let follow = |over: f64| 1.0 - (-1.0 / (over * rate)).exp();
        Volume { now: 0.0, heads: 0.0, waits: 0, rate, follow: follow(SMOOTHING), cut: follow(CUT), gain: gain(LOWEST, rate), state: 0.0 }
    }

    /// Makes output of `out` (Pa), heading for `volume`.
    pub fn apply(&mut self, out: &mut [f32], volume: f64) {
        // From silence or to it, the view is the same.
        if self.heads > 0.0 && volume > STEP * self.heads {
            self.waits = (WAIT * self.rate) as usize;
        }
        self.heads = volume;
        let down = volume > 0.0 && self.now > STEP * volume;
        for o in out.iter_mut() {
            if volume > self.now && self.waits > 0 {
                self.waits -= 1;
            } else {
                self.now += if down { self.cut } else { self.follow } * (volume - self.now);
            }
            let x = *o as f64;
            let heard = x - lowpass(x, &mut self.state, self.gain);
            *o = limit(heard * self.now / FULL_SCALE) as f32;
        }
    }
}
