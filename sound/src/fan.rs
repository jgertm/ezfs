//! A turbofan's fan, and the compressor behind it.
//!
//! **Fan**: Heidmann, "Interim Prediction Method for Fan and Compressor
//! Source Noise", NASA TM X-71763 (1979), third octaves at 1 m without
//! linings: each part's level goes with the fan's temperature rise, its
//! airflow, and the Mach number of the air at the blades' tips. The parts:
//!
//! - the blade-passing tone and its harmonics, from the intake and from the
//!   fan's duct;
//! - the broadband noise of the blades, from both;
//! - the buzz: past the speed of sound each blade carries a shock into the
//!   intake. No two blades are quite alike, so the shocks repeat only once a
//!   turn, and a tone is at every multiple of the shaft's speed. There is none
//!   below the speed of sound: not at idle, nor on the approach.
//!
//! The nacelle's linings take a part of each, which the method leaves out:
//! `Fan::lining`, from the certified noise and recordings.
//!
//! **Compressor**: its first two rotors' tones by the same method for one
//! stage. Its rise falls less with the power than the fan's: at idle
//! these lead.

use crate::exhaust::Place;
use crate::model::{Band, HAZE_Q, HAZES, Inputs, Ring, SPOOLS, TONES, WHINES, Whine};
use crate::spectrum::absorption;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fan {
    pub blades: f64,
    /// Its speed at 100 %, rev/min, and its diameter, m.
    pub rpm: f64,
    pub diameter: f64,
    /// The Mach number of the air at the tips at the design point
    /// (`tip_mach`).
    pub design: f64,
    /// What the linings of the intake and of the duct take, dB.
    pub lining: [f64; 2],
    /// The blades of the compressor's first two rotors, its speed at 100 %,
    /// rev/min, and its stages.
    pub core_blades: [f64; 2],
    pub core_rpm: f64,
    pub stages: f64,
}

pub const FAN_WORDS: usize = 11;

impl Fan {
    pub fn words(&self) -> [f64; FAN_WORDS] {
        let ([a, b], [c, d]) = (self.lining, self.core_blades);
        [1.0, self.blades, self.rpm, self.diameter, self.design, a, b, c, d, self.core_rpm, self.stages]
    }

    pub fn from_words(w: &[f64]) -> Option<Fan> {
        (w[0] != 0.0).then(|| Fan { blades: w[1], rpm: w[2], diameter: w[3], design: w[4], lining: [w[5], w[6]], core_blades: [w[7], w[8]], core_rpm: w[9], stages: w[10] })
    }
}

/// The humps of the buzz's spectrum: about a half, a quarter and an eighth of
/// the blade-passing frequency.
pub const HUMPS: usize = 3;

/// The buzz as heard.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Buzz {
    pub blades: f64,
    /// The fan's highest turns a second, for the last order that can be heard.
    pub top: f64,
    /// Of each engine: turns a second, and the third octave at the top of
    /// each hump, Pa rms.
    pub turns: [f64; SPOOLS],
    pub levels: [[f64; HUMPS]; SPOOLS],
}

/// The orders of the shaft that the buzz has at most: past them it is weaker
/// than the blades' broadband noise.
pub const BUZZ_ORDERS: usize = 160;

/// The mean square of an order of the buzz over that of the third octave at
/// its hump's top: Heidmann's Fig. 14, and a third octave has 0.23 n orders.
pub fn order(hump: usize, n: usize, blades: f64) -> f64 {
    let (at, below, above) = [(0.5, 30.0, 30.0), (0.25, 50.0, 50.0), (0.125, 50.0, 30.0)][hump];
    let x = (n as f64 / (at * blades)).log10();
    let third = 2f64.powf(1.0 / 6.0) - 2f64.powf(-1.0 / 6.0);
    10f64.powf(if x < 0.0 { below * x } else { -above * x } / 10.0) / (third * n as f64)
}

/// Heidmann's reference temperature rise, K (1 deg R), and airflow, kg/s (1 lb/s).
const RISE: f64 = 1.0 / 1.8;
const FLOW: f64 = 0.45359237;

/// The fan's hub over its tip: an estimate, as its intake has it.
const HUB: f64 = 0.3;

/// The directivity of the tones and of the broadband noise, from the intake
/// and from the duct, and of the buzz: Figs. 7, 13 and 16, dB at every 10
/// degrees from the angle given.
const TONES_AHEAD: (f64, &[f64]) = (0.0, &[-3.0, -1.5, 0.0, 0.0, 0.0, -1.2, -3.5, -6.8, -10.5, -14.5, -19.0]);
const TONES_BEHIND: (f64, &[f64]) = (60.0, &[-15.0, -11.0, -8.0, -5.0, -3.0, -1.0, 0.0, 0.0, -2.0, -5.5, -9.0, -13.0, -18.0]);
const NOISE_AHEAD: (f64, &[f64]) = (0.0, &[-2.0, -1.0, 0.0, 0.0, 0.0, -2.0, -4.5, -7.5, -11.0, -15.0, -19.5, -25.0]);
const NOISE_BEHIND: (f64, &[f64]) = (60.0, &[-15.8, -11.5, -8.0, -5.0, -2.7, -1.2, -0.3, 0.0, -2.0, -6.0, -10.0, -15.0, -20.0]);
const BUZZ: (f64, &[f64]) = (0.0, &[-9.5, -8.5, -7.0, -5.0, -2.0, 0.0, 0.0, -3.5, -7.5, -9.0, -9.5, -10.0, -10.5, -11.0, -11.5, -12.0, -12.5, -13.0, -13.5]);

/// The levels of the buzz's humps, dB, over the logarithm of the tips' Mach
/// number (Fig. 15): 30 at 1, the peak and its Mach number, and that at 2.
const PEAKS: [(f64, f64, f64); HUMPS] = [(1.146, 76.5, 64.5), (1.322, 77.5, 68.5), (1.61, 71.2, 66.5)];

/// What the fundamental loses where the duct does not carry the rotor's and the
/// vanes' pattern (Heidmann, eq. 6 and below), dB: every modern fan has
/// so many vanes. Past the speed of sound the rotor's own field is carried.
const CUT_OFF: f64 = 8.0;

/// The flight's speed at which the last of the eddies that a fan at rest
/// draws in are gone, m/s: an estimate.
const CLEAN: f64 = 40.0;

/// How much of a tone's power those eddies and the engine's small changes of
/// speed spread about it, and how far two engines' speeds differ, over their
/// mean: estimates. A recording of a 737-800's take-off (Eu6Apx94_po, 12 s)
/// has the tone spread over 25 Hz.
const SPREAD: f64 = 0.6;
const UNEVEN: f64 = 0.004;

/// What each harmonic past the second loses besides, dB: recordings
/// (Eu6Apx94_po, h_8Uqsgi3AM) have the double, and not those above it. An
/// estimate.
const PAST_THE_SECOND: f64 = 7.0;

/// The corners of the broadband noise over the blade-passing frequency:
/// within 2 dB of Heidmann's eq. (3) from half that frequency to ten times it.
/// Its whole power is `WHOLE` times its strongest third octave's.
const CORNERS: [f64; 3] = [1.2, 2.5, 5.0];
const WHOLE: f64 = 8.55;

/// What the compressor's tones and its broadband noise lose on their way out
/// through the fan and its vanes, dB: estimates, from recordings at idle
/// (L086x4G8Ovo, 36 s; h_8Uqsgi3AM, 22 s).
const BEHIND_THE_FAN: [f64; 2] = [32.0, 6.0];

fn along((from, table): (f64, &[f64]), degrees: f64) -> f64 {
    let x = (degrees - from) / 10.0;
    if x < 0.0 {
        // It falls on as it does from the first to the second.
        return table[0] + x * (table[1] - table[0]).abs();
    }
    let last = table.len() - 1;
    let i = (x as usize).min(last - 1);
    table[i] + (x - i as f64) * (table[i + 1] - table[i])
}

fn power(db: f64) -> f64 {
    10f64.powf(db / 10.0)
}

fn pressure(power: f64) -> f64 {
    20e-6 * power.sqrt()
}

/// The Mach number of the blades' tips and of the air there, for an airflow,
/// kg/s, at a stagnation density and speed of sound.
pub fn tip_mach(diameter: f64, turns: f64, flow: f64, density: f64, sound: f64) -> [f64; 2] {
    let area = std::f64::consts::FRAC_PI_4 * diameter * diameter * (1.0 - HUB * HUB);
    let passes = (flow / (area * density * sound)).max(0.0);
    // The flow through an area grows with the Mach number up to 1.
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..20 {
        let mid: f64 = 0.5 * (low + high);
        if mid * (1.0 + 0.2 * mid * mid).powi(-3) < passes { low = mid } else { high = mid }
    }
    let tip = std::f64::consts::PI * diameter * turns / sound * (1.0 + 0.2 * low * low).sqrt();
    [tip, tip.hypot(low)]
}

/// The level of a hump of the buzz over the fan's, dB.
fn hump((peak, most, at_two): (f64, f64, f64), mach: f64) -> f64 {
    let x = mach.ln();
    if mach < peak { 30.0 + (most - 30.0) * x / peak.ln() } else { most + (at_two - most) * (x - peak.ln()) / (2f64.ln() - peak.ln()) }
}

/// What `metres` of air leave of noise in a band.
fn through_air(b: Band, metres: f64) -> Band {
    // Where the air takes half.
    let (mut low, mut high) = (100.0f64, 40_000.0f64);
    for _ in 0..12 {
        let mid = (low * high).sqrt();
        if absorption(mid) * metres < 3.0 { low = mid } else { high = mid }
    }
    // The power of white noise through the band's filters.
    let of = |b: &Band| b.high * b.high / (b.high + b.low) * b.end / (b.high + b.end) * b.end / (b.low + b.end);
    let end = b.end / (b.end / low).hypot(1.0);
    let far = Band { end, high: b.high / (b.high / low).hypot(1.0), ..b };
    Band { rms: b.rms * (of(&far) / of(&b)).sqrt().min(1.0), ..far }
}

/// The tones, the haze about them, the noise and the buzz of the aircraft's
/// turbofans, `heard` the Doppler factor.
pub fn heard(fan: &Fan, s: &Inputs, heard: f64) -> ([Whine; WHINES], [Ring; HAZES], Band, Buzz) {
    let mut whines = [Whine::default(); WHINES];
    let mut buzz = Buzz { blades: fan.blades, top: 1.1 * fan.rpm / 60.0, ..Buzz::default() };
    let (mut noise, mut middle) = (0.0, 0.0);
    let mut hazes = [(0.0, 0.0); HAZES];
    let running = s.jets.iter().filter(|j| j.fan_rise > 0.0).count();
    // Each of the first jets stands for its share of all.
    let share = running.max(SPOOLS) as f64 / SPOOLS as f64;
    let mut far = 0.0f64;
    for (i, j) in s.jets.iter().take(SPOOLS).enumerate().filter(|(_, j)| j.fan_rise > 0.0) {
        let place = Place::new(s, j.nozzle);
        let degrees = place.theta.to_degrees();
        far = far.max(place.distance);
        let ram = 1.0 + 0.2 * (place.flight / place.sound).powi(2);
        let flow = j.flow + j.bypass_flow;
        let turns = j.speed * (1.0 + UNEVEN * (0.5 - i as f64)) * fan.rpm / 60.0;
        let [tip, mach] = tip_mach(fan.diameter, turns, flow, s.density * ram.powf(2.5), place.sound * ram.sqrt());
        let level = |rise: f64, flow: f64| 20.0 * (rise / RISE).log10() + 10.0 * (flow / FLOW * share).log10() - 20.0 * place.distance.log10();
        let fans = level(j.fan_rise, flow);
        let design = 20.0 * fan.design.max(1.0).log10();
        let lined = |db: f64, at: usize| power(fans + db - fan.lining[at]);
        let air = |f: f64| -absorption(f) * place.distance;

        // Figs. 10 and 4, with their falls past the speeds of their peaks.
        let ahead = if mach > 0.72 {
            (60.5 + design + 50.0 * (mach / 0.72).log10()).min(59.5 + 80.0 * (fan.design.max(1.0) / mach).log10())
        } else {
            60.5 + design
        };
        let fall = 20.0 * mach.max(1.0).log10();
        let tones = lined(ahead + along(TONES_AHEAD, degrees), 0) + lined(63.0 + design - fall + along(TONES_BEHIND, degrees), 1);
        let still = (1.0 - place.flight / CLEAN).max(0.0);
        let cut = CUT_OFF * ((1.05 - tip) / 0.1).clamp(0.0, 1.0);
        let row = &mut whines[i * TONES..(i + 1) * TONES];
        for (k, tone) in row.iter_mut().take(TONES - 2).enumerate() {
            let k = k as f64;
            let frequency = (k + 1.0) * fan.blades * turns * heard;
            let harmonic = power(-3.0 * k - if k == 0.0 { cut } else { 0.0 }) + still * power(-10.0 * k);
            let lost = air(frequency) - PAST_THE_SECOND * (k - 1.0).max(0.0);
            *tone = Whine { frequency, level: pressure(2.0 * tones * harmonic * power(lost)) };
        }
        for (haze, tone) in hazes.iter_mut().zip(row.iter_mut()) {
            let power = tone.level * tone.level / 2.0;
            *haze = (haze.0 + SPREAD * power, haze.1 + SPREAD * power * tone.frequency);
            tone.level *= (1.0 - SPREAD).sqrt();
        }

        // The compressor's rise, of one stage.
        let stage = (j.delivery_temperature - place.temperature * ram - j.fan_rise) / fan.stages;
        let core = level(stage.max(1e-3), j.flow) + 60.5 ;
        let core = power(core + along(TONES_AHEAD, degrees) - fan.lining[0]) + power(core + along(TONES_BEHIND, degrees) - fan.lining[1]);
        for (tone, blades) in row[TONES - 2..].iter_mut().zip(fan.core_blades) {
            let frequency = blades * j.core_speed * fan.core_rpm / 60.0 * heard;
            *tone = Whine { frequency, level: pressure(2.0 * core * power(air(frequency) - BEHIND_THE_FAN[0])) };
        }

        let ahead = 58.5 + design - 20.0 * (mach / 0.9).max(1.0).log10() + along(NOISE_AHEAD, degrees);
        let behind = 60.0 + design - fall + along(NOISE_BEHIND, degrees);
        let both = WHOLE * (lined(ahead, 0) + lined(behind, 1));
        // The compressor's is about as much weaker than its tones.
        let within = WHOLE * core * power(-BEHIND_THE_FAN[1]);
        noise += both + within;
        middle += both * (fan.blades * turns * heard).ln() + within * row[TONES - 2].frequency.max(1.0).ln();

        buzz.turns[i] = turns * heard;
        if mach > 1.0 {
            for (h, of) in PEAKS.into_iter().enumerate() {
                let frequency = fan.blades * turns * heard * [0.5, 0.25, 0.125][h];
                buzz.levels[i][h] = pressure(lined(hump(of, mach) + along(BUZZ, degrees) + air(frequency), 0));
            }
        }
    }
    let hiss = if noise > 0.0 {
        let [low, high, end] = CORNERS.map(|c| c * (middle / noise).exp());
        through_air(Band { low, high, end, rms: pressure(noise) }, far)
    } else {
        Band::default()
    };
    let rings = hazes.map(|(power, middle)| if power > 0.0 { Ring { frequency: middle / power, q: HAZE_Q, level: power.sqrt() } } else { Ring::default() });
    (whines, rings, hiss, buzz)
}

/// The points of a turn that the synthesizer has the buzz at.
const POINTS: usize = 2048;

/// How unlike the orders are, dB: an estimate, from the orders that stand out
/// in a recording from the 737-800's cockpit (66IPmmyPmmc, 16 s).
const UNLIKE: f64 = 6.0;

/// One turn of the buzz of each engine, a hump each, in proportion to
/// `Buzz::levels`.
pub(crate) struct Turn {
    of: (f64, f64),
    points: Vec<[[f32; HUMPS]; SPOOLS]>,
    phases: [f64; SPOOLS],
    now: Buzz,
}

impl Turn {
    pub(crate) fn new() -> Turn {
        Turn { of: (0.0, 0.0), points: vec![[[0.0; HUMPS]; SPOOLS]; POINTS], phases: [0.0; SPOOLS], now: Buzz::default() }
    }

    /// Makes ready for a buzz, and says whether there is one to hear.
    pub(crate) fn begin(&mut self, aim: &Buzz, key: u32, rate: f64, highest: f64) -> bool {
        let loud = |b: &Buzz| b.levels.iter().flatten().any(|l| *l > 1e-9);
        if loud(aim) && self.of != (aim.blades, aim.top) {
            self.of = (aim.blades, aim.top);
            self.points.fill(Default::default());
            for engine in 0..SPOOLS {
                for n in (1..=BUZZ_ORDERS).take_while(|n| *n as f64 * aim.top < highest * rate) {
                    let h = noise::xxh32(key, &[engine as u32, n as u32]);
                    // As much power as the mean's, whatever `UNLIKE`.
                    let unlike = (UNLIKE / 20.0 * std::f64::consts::LN_10) * (crate::synth::white(h, 0) - UNLIKE / 20.0 * std::f64::consts::LN_10);
                    let sizes: [f64; HUMPS] = std::array::from_fn(|hump| (2.0 * order(hump, n, aim.blades)).sqrt() * unlike.exp());
                    let (step, start) = (std::f64::consts::TAU * n as f64 / POINTS as f64, std::f64::consts::PI * crate::synth::white(h, 1) / 3f64.sqrt());
                    let ((s1, c1), (mut s, mut c)) = (step.sin_cos(), start.sin_cos());
                    for point in &mut self.points {
                        for (p, size) in point[engine].iter_mut().zip(sizes) {
                            *p += (size * s) as f32;
                        }
                        (s, c) = (s * c1 + c * s1, c * c1 - s * s1);
                    }
                }
            }
        }
        loud(aim) || loud(&self.now)
    }

    /// The next sample, the voices following `aim` by `k`.
    pub(crate) fn next(&mut self, aim: &Buzz, rate: f64, k: f64) -> f64 {
        let mut out = 0.0;
        for i in 0..SPOOLS {
            let turns = &mut self.now.turns[i];
            // One that starts is at its speed at once.
            *turns = if *turns == 0.0 { aim.turns[i] } else { *turns + k * (aim.turns[i] - *turns) };
            self.phases[i] = (self.phases[i] + *turns / rate).fract();
            let at = self.phases[i] * POINTS as f64;
            let (n, part) = (at as usize % POINTS, at.fract());
            let (a, b) = (&self.points[n][i], &self.points[(n + 1) % POINTS][i]);
            for h in 0..HUMPS {
                let level = &mut self.now.levels[i][h];
                *level += k * (aim.levels[i][h] - *level);
                out += *level * (a[h] as f64 + part * (b[h] - a[h]) as f64);
            }
        }
        out
    }
}
