//! Blast waves: the aircraft's guns, their rounds that hit, and
//! explosions near it.
//!
//! A blast is a pressure that jumps to its peak and falls through zero to
//! an underpressure, p (1 - t/T) exp(-t/T) (F. G. Friedlander, "The
//! diffraction of sound pulses", Proc. R. Soc. A 186, 1946), and after it
//! what the hot gas does, a noise that dies away.
//!
//! Each shot is one of the simulation's, heard at its own time. The page
//! says once a frame when the last shots were fired, by the round's
//! clock, and by which ways a shot comes (`gunfire`); the synthesiser
//! keeps that clock between frames and strikes each shot when it is due.

use crate::synth::{gain, lowpass, white};

/// The noise after a blast: its rms at first over the blast's peak, a
/// shot's and an explosion's, how long it lasts, over T, and its low-pass
/// corner, over 1 / T.
const SHOT: f64 = 0.3;
const FIRE: f64 = 0.4;
const LASTS: f64 = 8.0;
/// The same for what comes back from the ground, near and far.
const ROLL: f64 = 0.06;
const ROLLS: f64 = 160.0;
const CORNER: f64 = 2.0;

/// How unlike two shots are, rms over the mean.
const UNLIKE: f64 = 0.15;

/// A blast as it is at the listener: its peak, Pa, and its T, s.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Blast {
    pub peak: f64,
    pub time: f64,
}

impl Blast {
    /// One of a peak at 1 m, Pa, and a T, s, at a distance (m).
    pub fn at(peak: f64, time: f64, distance: f64) -> Blast {
        Blast { peak: peak / distance.max(1.0), time }
    }
}

/// A wave by one way: how long after its cause it is heard, s, its peak,
/// Pa, its T, s, and what the air has left of it, a low-pass corner, Hz.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wave {
    pub delay: f64,
    pub peak: f64,
    pub time: f64,
    pub corner: f64,
}

/// The last shots that are told each frame: more than any gun here fires
/// in a frame of a twentieth of a second.
pub const SHOTS: usize = 16;
pub const HITS: usize = 8;

/// The guns, by the round's clock, s.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Guns {
    pub now: f64,
    /// All shots so far, and when the last of them were fired, the
    /// newest first.
    pub fired: f64,
    pub at: [f64; SHOTS],
    /// From the muzzle, off the ground, and the round's own shock wave.
    pub ways: [Wave; 3],
    /// What a shot is in the cockpit by the structure, Pa: the blow of
    /// its recoil and the bolt's metal.
    pub blow: f64,
    pub metal: f64,
    /// Between a gun's shots, s, in which its bolt goes back and forward.
    pub every: f64,
}

/// The rounds that hit: how many, when the last are heard, by the round's
/// clock, and how loud each is there, the newest first; and their T and
/// corner.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hits {
    pub count: f64,
    pub heard: [f64; HITS],
    pub peaks: [f64; HITS],
    pub time: f64,
    pub corner: f64,
}

/// What is heard of guns and explosions.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Blasts {
    pub guns: Guns,
    pub hits: Hits,
    /// The explosions heard since the start, and the last one's blast.
    pub bursts: f64,
    pub burst: Blast,
}

/// The number of `Blasts::words`.
pub const WORDS: usize = 2 + SHOTS + 12 + 3 + 1 + 2 * HITS + 2 + 3;

impl Blasts {
    pub fn words(&self) -> [f64; WORDS] {
        let (g, h) = (&self.guns, &self.hits);
        let mut all = [g.now, g.fired]
            .into_iter()
            .chain(g.at)
            .chain(g.ways.into_iter().flat_map(|w| [w.delay, w.peak, w.time, w.corner]))
            .chain([g.blow, g.metal, g.every, h.count])
            .chain(h.heard)
            .chain(h.peaks)
            .chain([h.time, h.corner, self.bursts, self.burst.peak, self.burst.time]);
        std::array::from_fn(|_| all.next().unwrap_or(0.0))
    }

    pub fn from_words(w: [f64; WORDS]) -> Blasts {
        let mut w = w.into_iter();
        let mut one = || w.next().unwrap_or(0.0);
        Blasts {
            guns: Guns {
                now: one(),
                fired: one(),
                at: std::array::from_fn(|_| one()),
                ways: std::array::from_fn(|_| Wave { delay: one(), peak: one(), time: one(), corner: one() }),
                blow: one(),
                metal: one(),
                every: one(),
            },
            hits: Hits { count: one(), heard: std::array::from_fn(|_| one()), peaks: std::array::from_fn(|_| one()), time: one(), corner: one() },
            bursts: one(),
            burst: Blast { peak: one(), time: one() },
        }
    }
}

/// What a sample changes in the blasts of one T, worked out once a call.
#[derive(Clone, Copy, Default)]
struct Pace {
    step: f64,
    left: f64,
    fades: f64,
    dark: f64,
    even: f64,
    air: f64,
}

impl Pace {
    /// For a T, s, and a low-pass corner of the way, Hz.
    fn new(time: f64, lasts: f64, corner: f64, rate: f64) -> Pace {
        let time = time.max(1e-4);
        let step = 1.0 / (time * rate);
        let dark = gain(CORNER / time, rate);
        Pace { step, left: (-step).exp(), fades: (-step / lasts).exp(), dark, even: 1.0 / dark.sqrt(), air: gain(corner.max(100.0), rate) }
    }

    fn of(wave: &Wave, lasts: f64, rate: f64) -> Pace {
        Pace::new(wave.time, lasts, wave.corner, rate)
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
    air: f64,
}

impl Dying {
    fn strike(&mut self, peak: f64, noise: f64) {
        self.fall += peak;
        self.noise = self.noise.hypot(noise * peak);
    }

    /// The pressure now, through the air on its way, and a sample on.
    fn next(&mut self, pace: &Pace, noise: f64) -> f64 {
        if self.fall.abs() + self.noise < 1e-6 {
            *self = Dying::default();
            return 0.0;
        }
        let p = self.fall - self.under + self.noise * lowpass(noise, &mut self.state, pace.dark) * pace.even;
        self.under = (self.under + self.fall * pace.step) * pace.left;
        self.fall *= pace.left;
        self.noise *= pace.fades;
        lowpass(p, &mut self.air, pace.air)
    }

    fn silent(&self) -> bool {
        self.fall == 0.0 && self.noise == 0.0
    }
}

/// Waves on their way, in the order in which they come: when each is due,
/// by the round's clock, and its peak.
const WAITING: usize = 512;
/// Below this no wave is heard, Pa: an echo from far below.
const FAINT: f64 = 0.01;
struct Waiting {
    due: [(f64, f64); WAITING],
    first: usize,
    count: usize,
}

impl Default for Waiting {
    fn default() -> Waiting {
        Waiting { due: [(0.0, 0.0); WAITING], first: 0, count: 0 }
    }
}

impl Waiting {
    /// One long past at `now` is not heard any more: a replay was moved on.
    fn push(&mut self, at: f64, peak: f64, now: f64) {
        if self.count < WAITING && peak > FAINT && at > now - APART {
            self.due[(self.first + self.count) % WAITING] = (at, peak);
            self.count += 1;
        }
    }

    /// The next that is due, if one is.
    fn come(&mut self, now: f64) -> Option<f64> {
        let (at, peak) = self.due[self.first];
        if self.count == 0 || at > now {
            return None;
        }
        self.first = (self.first + 1) % WAITING;
        self.count -= 1;
        Some(peak)
    }
}

/// What the airframe does with a gun's blow, and the gun's own metal, as
/// the pilot hears it: frequency, Hz, Q and share. The wing's and the
/// floor's panels, and the receiver and bolt. Estimated: no recording in
/// the cockpit was found.
const PANELS: [[f64; 3]; 3] = [[62.0, 2.5, 1.0], [128.0, 4.0, 0.6], [245.0, 5.0, 0.35]];
const METAL: [[f64; 3]; 3] = [[920.0, 9.0, 0.5], [2150.0, 14.0, 1.0], [3900.0, 16.0, 0.6]];

/// When the bolt strikes the back of the gun and when it closes, of the
/// time between two shots, and how hard.
const BOLT: [[f64; 2]; 2] = [[0.35, 0.7], [0.85, 1.0]];

/// Rings struck and dying away: a point that turns and falls in.
#[derive(Clone, Copy, Default)]
struct Rings {
    at: [[f64; 2]; 3],
}

impl Rings {
    fn strike(&mut self, peak: f64, kinds: &[[f64; 3]; 3]) {
        self.at.iter_mut().zip(kinds).for_each(|(z, k)| z[0] += peak * k[2]);
    }

    fn next(&mut self, turns: &[[f64; 2]; 3]) -> f64 {
        let mut sum = 0.0;
        for (z, [c, s]) in self.at.iter_mut().zip(turns) {
            *z = [z[0] * c - z[1] * s, z[0] * s + z[1] * c];
            sum += z[1];
        }
        sum
    }

    fn silent(&self) -> bool {
        self.at.as_flattened().iter().all(|x| x.abs() < 1e-6)
    }
}

/// One sample's turn of each ring.
fn turns(kinds: &[[f64; 3]; 3], rate: f64) -> [[f64; 2]; 3] {
    kinds.map(|[f, q, _]| {
        let (sin, cos) = (std::f64::consts::TAU * f / rate).sin_cos();
        let left = (-std::f64::consts::PI * f / (q * rate)).exp();
        [left * cos, left * sin]
    })
}

/// How soon the clock follows the page's, a share of the way each frame,
/// and from how far apart it is set anew, s.
const FOLLOWS: f64 = 0.08;
const APART: f64 = 0.12;

/// The N waves at once in the air about the listener.
const CRACKS: usize = 8;

/// What the synthesiser keeps of the blasts from sample to sample.
#[derive(Default)]
pub(crate) struct Sounding {
    /// The round's clock now, as the page last told it, and how much
    /// later than it says a wave is struck: for a shot of a frame to be
    /// struck at its own time the frame must have come.
    clock: f64,
    told: f64,
    late: f64,
    started: bool,
    fired: f64,
    hits: f64,
    bursts: f64,
    shots: u32,
    ways: [Waiting; 3],
    inner: [Waiting; 3],
    struck: Waiting,
    muzzle: Dying,
    ground: Dying,
    hit: Dying,
    explosions: Dying,
    /// The N waves: how long each has lasted, s, and its peak.
    cracks: [(f64, f64); CRACKS],
    crack: usize,
    air: f64,
    panels: Rings,
    metal: Rings,
    turns: [[[f64; 2]; 3]; 2],
    /// Of the muzzle's blasts, the ground's, the hits' and the explosions'.
    paces: [Pace; 4],
    crack_air: f64,
    busy: bool,
}

impl Sounding {
    /// What a call of the synthesiser begins with: `key` is the noise's.
    /// Fewer shots, hits or explosions than it knew of are another round's.
    pub fn begin(&mut self, now: &Blasts, rate: f64, key: u32) {
        if now.bursts > self.bursts {
            self.explosions.strike(now.burst.peak, FIRE);
        }
        self.bursts = now.bursts;

        let g = &now.guns;
        if !self.started || g.fired < self.fired || now.hits.count < self.hits {
            // What was fired before the page began is not heard.
            let late = if self.started { self.late } else { 0.02 };
            let left = std::mem::take(self);
            *self = Sounding { started: true, clock: g.now, told: g.now, late, fired: g.fired, hits: now.hits.count, bursts: left.bursts, shots: left.shots, explosions: left.explosions, ..Sounding::default() };
        }
        self.turns = [turns(&PANELS, rate), turns(&METAL, rate)];
        let hit = Wave { time: now.hits.time, corner: now.hits.corner, ..Wave::default() };
        self.paces = [Pace::of(&g.ways[0], LASTS, rate), Pace::of(&g.ways[1], ROLLS, rate), Pace::of(&hit, LASTS, rate), Pace::new(now.burst.time, LASTS, 20_000.0, rate)];
        self.crack_air = gain(g.ways[2].corner.max(100.0), rate);
        if g.now != self.told {
            let frame = g.now - self.told;
            let off = g.now - self.clock;
            self.clock += if off.abs() > APART { off } else { FOLLOWS * off };
            if (0.0..APART).contains(&frame) {
                // Soon enough for a longer frame, and slowly back.
                let more = 1.1 * frame + 0.008 - self.late;
                self.late += more * if more > 0.0 { 0.5 } else { 0.01 };
            }
            self.told = g.now;
        }
        let clock = self.clock - self.late;
        for i in (0..((g.fired - self.fired) as usize).min(SHOTS)).rev() {
            self.shots = self.shots.wrapping_add(1);
            let hash = noise::xxh32(key, &[self.shots]);
            let size = 1.0 + UNLIKE * white(hash, 0);
            for (waiting, way) in self.ways.iter_mut().zip(&g.ways) {
                waiting.push(g.at[i] + way.delay, way.peak * size, clock);
            }
            self.inner[0].push(g.at[i], g.blow * size, clock);
            for (waiting, [when, hard]) in self.inner[1..].iter_mut().zip(BOLT) {
                waiting.push(g.at[i] + when * g.every, g.metal * hard * (1.0 + 2.0 * UNLIKE * white(hash, 1)), clock);
            }
        }
        self.fired = g.fired;
        let h = &now.hits;
        for i in (0..((h.count - self.hits) as usize).min(HITS)).rev() {
            self.struck.push(h.heard[i], h.peaks[i], clock);
        }
        self.hits = h.count;
        self.busy = self.ways.iter().chain(&self.inner).any(|w| w.count > 0)
            || self.struck.count > 0
            || ![self.muzzle, self.ground, self.hit, self.explosions].iter().all(Dying::silent)
            || !(self.panels.silent() && self.metal.silent())
            || self.cracks.iter().any(|c| c.1 > 0.0);
    }

    /// Whether there is nothing to hear.
    pub fn silent(&self) -> bool {
        !self.busy
    }

    /// The clock goes on by `seconds` with nothing to hear.
    pub fn pass(&mut self, seconds: f64) {
        self.clock += seconds;
    }

    /// A sample's pressure, Pa, in the air and in the cockpit by the
    /// structure: `key` and `sample` are the noise's.
    pub fn next(&mut self, now: &Blasts, rate: f64, key: u32, sample: u64) -> (f64, f64) {
        let clock = self.clock - self.late;
        while let Some(peak) = self.ways[0].come(clock) {
            self.muzzle.strike(peak, SHOT);
        }
        while let Some(peak) = self.ways[1].come(clock) {
            self.ground.strike(peak, ROLL);
        }
        while let Some(peak) = self.ways[2].come(clock) {
            self.cracks[self.crack] = (0.0, peak);
            self.crack = (self.crack + 1) % CRACKS;
        }
        while let Some(peak) = self.inner[0].come(clock) {
            self.panels.strike(peak, &PANELS);
            self.metal.strike(0.5 * peak * now.guns.metal / now.guns.blow.max(1e-9), &METAL);
        }
        for waiting in &mut self.inner[1..] {
            while let Some(peak) = waiting.come(clock) {
                self.metal.strike(peak, &METAL);
            }
        }
        while let Some(peak) = self.struck.come(clock) {
            self.hit.strike(peak, FIRE);
        }
        self.clock += 1.0 / rate;

        let hash = noise::xxh32(key, &[sample as u32, (sample >> 32) as u32]);
        let other = noise::xxh32(key, &[sample as u32, (sample >> 32) as u32, 1]);
        let crack = &now.guns.ways[2];
        let mut shock = 0.0;
        for (age, peak) in self.cracks.iter_mut().filter(|c| c.1 > 0.0) {
            // An N: from its peak down to as far below.
            let way = *age / crack.time.max(1e-4);
            if way < 1.0 {
                shock += *peak * (1.0 - 2.0 * way);
                *age += 1.0 / rate;
            } else {
                *peak = 0.0;
            }
        }
        let shock = lowpass(shock, &mut self.air, self.crack_air);
        let [muzzle, ground, hit, burst] = &self.paces;
        let outside = self.muzzle.next(muzzle, white(hash, 0))
            + self.ground.next(ground, white(hash, 1))
            + shock
            + self.hit.next(hit, white(other, 0))
            + self.explosions.next(burst, white(other, 1));
        (outside, self.panels.next(&self.turns[0]) + self.metal.next(&self.turns[1]))
    }
}
