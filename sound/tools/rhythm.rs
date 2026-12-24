//! What an idling piston engine repeats every cycle, from a recording of it:
//! the levels and phases of its orders and the swells of its noise, for
//! `[[sound.exhaust.piston.idle]]` (`sound::exhaust::Rhythm`).
//!
//! It follows the engine's speed through the recording, takes the mean of its
//! cycles, and changes the synthesizer's until that repeats the same mean.
//! At idle a little of `Piston::orders` is heard as well, with phases of its
//! own, so a cycle begun elsewhere has another table and the same sound.
//! sound/README.md says how to run it.

use audio::{Audio, found};
use cases::{Recordings, cases, heard};
use clap::Parser;
use flights::{Listeners, RATE};
use sound::exhaust::{ORDERS, Orders, Rhythm, SWELLS};
use sound::model::{Band, Tone};
use sound::spectrum::{between, fft};
use std::f64::consts::TAU;
use std::path::PathBuf;

// Both have more than this needs.
#[allow(dead_code)]
mod audio;
mod cases;
#[allow(dead_code)]
mod flights;

#[derive(Parser)]
struct Args {
    /// The aircraft's built flight model (flight.json) and glTF model, and its
    /// recordings.toml.
    #[arg(long)]
    flight: PathBuf,
    #[arg(long)]
    model: PathBuf,
    #[arg(long)]
    list: PathBuf,
    #[command(flatten)]
    audio: Audio,
    /// Times the synthesizer is corrected.
    #[arg(long, default_value_t = 8)]
    rounds: usize,
}

/// Samples of a cycle, once at an even speed, and the cycles of a block: its
/// orders are four bins apart, and a window parts them.
const CYCLE: usize = 4096;
const BLOCK: usize = 4;

/// Where the hiss is, Hz.
const HISS: (f64, f64) = (1200.0, 5000.0);

/// The lowest tone that is heard, Hz: below it a recording has the wind and
/// the hand that holds the camera.
const HEARD: f64 = 20.0;

/// The engine's cycles a second through `x`, each 50 ms, about `mean`: the
/// smooth path along which the orders' lines are strongest.
fn speeds(x: &[f32], mean: f64) -> Vec<f64> {
    const N: usize = 1 << 15;
    const PATHS: usize = 81;
    let hop = (0.05 * RATE) as usize;
    let about = |i: usize| mean * (1.0 + 0.04 * (i as f64 / (PATHS / 2) as f64 - 1.0));
    let starts: Vec<usize> = (0..).map(|k| k * hop).take_while(|a| a + N <= x.len()).collect();
    let scores = laps::parallel::map(&starts, |_, a| {
        let p = sound::spectrum::power(&x[*a..a + N]);
        let level = |f: f64| {
            let at = f * N as f64 / RATE;
            let (i, t) = (at as usize, at.fract());
            (p[i] * (1.0 - t) + p[i + 1] * t).powf(0.25)
        };
        let scores: Vec<f64> = (0..PATHS).map(|i| (4..=24).map(|k| level(about(i) * k as f64)).sum()).collect();
        let top = scores.iter().cloned().fold(1e-30, f64::max);
        scores.iter().map(|s| s / top).collect::<Vec<f64>>()
    });
    // Viterbi's: a step to the next path costs as much as a hundredth of a line.
    let mut best = scores[0].clone();
    let mut from = Vec::new();
    for s in &scores[1..] {
        let step: Vec<(usize, f64)> = (0..PATHS)
            .map(|i| (0..PATHS).map(|j| (j, best[j] - 0.01 * i.abs_diff(j) as f64)).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap())
            .collect();
        best = step.iter().zip(s).map(|(b, s)| b.1 + s).collect();
        from.push(step.iter().map(|b| b.0).collect::<Vec<_>>());
    }
    let mut at = (0..PATHS).max_by(|a, b| best[*a].total_cmp(&best[*b])).unwrap();
    let mut path = vec![at];
    for from in from.iter().rev() {
        at = from[at];
        path.push(at);
    }
    path.iter().rev().map(|i| about(*i)).collect()
}

/// `x` with every cycle in `CYCLE` samples.
fn evened(x: &[f64], speeds: &[f64]) -> Vec<f64> {
    // A speed is that of the middle of its window.
    let speed = |i: usize| {
        let at = ((i as f64 / RATE - (1 << 14) as f64 / RATE) / 0.05).clamp(0.0, (speeds.len() - 1) as f64);
        let (k, t) = (at as usize, at.fract());
        speeds[k] * (1.0 - t) + speeds[(k + 1).min(speeds.len() - 1)] * t
    };
    let (mut out, mut phase) = (Vec::new(), 0.0);
    for i in 0..x.len() - 1 {
        let next = phase + speed(i) / RATE * CYCLE as f64;
        while (out.len() as f64) < next {
            let t = (out.len() as f64 - phase) / (next - phase);
            out.push(x[i] * (1.0 - t) + x[i + 1] * t);
        }
        phase = next;
    }
    out
}

/// A complex number.
type Complex = (f64, f64);

fn times(a: Complex, b: Complex) -> Complex {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

fn size(a: Complex) -> f64 {
    a.0.hypot(a.1)
}

/// `z` with its cycle begun a part `d` of a cycle later: order `i + 1` turns
/// as many times as far.
fn shifted(z: &[Complex], d: f64) -> Vec<Complex> {
    z.iter().enumerate().map(|(i, z)| {
        let (sin, cos) = (TAU * d * (i + 1) as f64).sin_cos();
        times(*z, (cos, sin))
    }).collect()
}

/// The part of a cycle by which `z` is best shifted to be as `like`.
fn lag(z: &[Complex], like: &[Complex]) -> f64 {
    let alike = |d: f64| shifted(z, d).iter().zip(like).map(|(a, b)| a.0 * b.0 + a.1 * b.1).sum::<f64>();
    let widest = (0..1000).map(|k| k as f64 / 1000.0).max_by(|a, b| alike(*a).total_cmp(&alike(*b))).unwrap();
    (-20..=20).map(|k| widest + k as f64 / 20_000.0).max_by(|a, b| alike(*a).total_cmp(&alike(*b))).unwrap()
}

/// The mean cycle: its orders, its hiss's swells over the hiss, and the part
/// of each order's power that is the same in every block.
struct Mean {
    orders: Vec<Complex>,
    swells: Vec<Complex>,
    steady: Vec<f64>,
}

/// The mean cycle of `x` at about `speed` cycles a second, begun where that
/// of `like` begins.
fn mean(x: &[f32], speed: f64, like: Option<&[Complex]>) -> Mean {
    let speeds = speeds(x, speed);
    // The hiss's swells: half those of its power.
    let square: Vec<f32> = between(x, RATE, HISS.0, HISS.1).iter().map(|v| v * v).collect();
    let square = between(&square, RATE, 0.0, 200.0);
    let level = square.iter().map(|v| *v as f64).sum::<f64>() / square.len() as f64;
    let transform = |x: Vec<f64>, count: usize| -> Vec<Vec<Complex>> {
        evened(&x, &speeds)
            .chunks_exact(BLOCK * CYCLE)
            .map(|block| {
                let n = block.len();
                let mut re: Vec<f64> = block.iter().enumerate().map(|(i, x)| x * (1.0 - (TAU * i as f64 / n as f64).cos())).collect();
                let mut im = vec![0.0; n];
                fft(&mut re, &mut im);
                (1..=count).map(|k| (2.0 * re[k * BLOCK] / n as f64, 2.0 * im[k * BLOCK] / n as f64)).collect()
            })
            .collect()
    };
    let orders = transform(x.iter().map(|v| *v as f64).collect(), ORDERS);
    let swells = transform(square.iter().map(|v| *v as f64 / level / 2.0).collect(), SWELLS);
    let average = |of: &[Vec<Complex>]| -> Vec<Complex> {
        let n = of.len() as f64;
        (0..of[0].len()).map(|k| of.iter().fold((0.0, 0.0), |a, z| (a.0 + z[k].0 / n, a.1 + z[k].1 / n))).collect()
    };
    let mut about = like.map_or_else(|| orders[orders.len() / 2].clone(), <[Complex]>::to_vec);
    let (mut lined, mut lined_swells) = (vec![], vec![]);
    for _ in 0..if like.is_some() { 1 } else { 12 } {
        let lags: Vec<f64> = orders.iter().map(|z| lag(z, &about)).collect();
        lined = orders.iter().zip(&lags).map(|(z, d)| shifted(z, *d)).collect::<Vec<_>>();
        lined_swells = swells.iter().zip(&lags).map(|(z, d)| shifted(z, *d)).collect::<Vec<_>>();
        about = average(&lined);
    }
    let steady = about.iter().enumerate().map(|(k, m)| size(*m).powi(2) / (lined.iter().map(|z| size(z[k]).powi(2)).sum::<f64>() / lined.len() as f64).max(1e-30)).collect();
    Mean { orders: about, swells: average(&lined_swells), steady }
}

/// A tone whose Fourier coefficient, doubled, is `z`.
fn tone(z: Complex) -> Tone {
    Tone { cos: z.0, sin: -z.1 }
}

/// Tones as flight.toml has them: the level, dB, and the phase, degrees.
fn table(name: &str, tones: &[Tone]) -> String {
    let cell = |t: &Tone| {
        let db = 20.0 * t.amplitude().max(1e-9).log10();
        if db < -60.0 { "[-80, 0]".into() } else { format!("[{db:.1}, {:.0}]", t.sin.atan2(t.cos).to_degrees()) }
    };
    let rows: String = tones.chunks(6).map(|row| format!("    {},\n", row.iter().map(cell).collect::<Vec<String>>().join(", "))).collect();
    format!("{name} = [\n{rows}]\n")
}

fn main() {
    let args = Args::parse();
    let read = |p: &PathBuf| std::fs::read_to_string(found(p)).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let list: Recordings = toml::from_str(&read(&args.list)).expect("the list of recordings");
    let text = read(&args.flight);
    let ac = sim::Aircraft::from_json(&text).unwrap();
    let base = session::sound::aircraft(&ac, &session::sound::table(&text).unwrap().expect("the aircraft's [sound]"));
    let piston = base.exhaust.and_then(|e| e.piston).expect("a piston engine");
    let cases = cases(&ac, &Listeners::new(&ac, &std::fs::read(found(&args.model)).expect("the model")), &list, 13.0);

    for (place, name) in ["chase", "cockpit"].into_iter().enumerate() {
        let Some(r) = list.of("idle", name) else { continue };
        let case = cases.iter().find(|c| (c.power, c.place) == ("idle", name)).unwrap();
        let speed = case.frames[0].shaft_speed / TAU * piston.gearing / 2.0;
        let real = mean(&args.audio.of(&r.video, r.from, r.to), speed, None);
        let plain = Rhythm { orders: Orders(piston.orders.map(|a| Tone { cos: a, sin: 0.0 })), swells: Default::default(), hiss: Band::default(), rumble: Band::default(), propeller: 1.0 };
        let mut now = piston.idle.map_or(plain, |places| places[place]);
        let sum = |z: &mut dyn Iterator<Item = f64>| z.map(|a| a * a).sum::<f64>().sqrt();
        let mut target = real.orders.clone();
        for (i, z) in target.iter_mut().enumerate().filter(|(i, _)| (i + 1) as f64 * speed < HEARD) {
            *z = (0.0, 0.0);
            now.orders.0[i] = Tone::default();
        }
        // Noise alone, in so many blocks, has swells about so deep.
        now.swells = std::array::from_fn(|i| if size(real.swells[i]) > 0.02 { tone(real.swells[i]) } else { Tone::default() });
        for round in 0..args.rounds {
            let mut aircraft = base;
            let mut places = piston.idle.unwrap_or([plain; 2]);
            places[place] = now;
            aircraft.exhaust.as_mut().unwrap().piston.as_mut().unwrap().idle = Some(places);
            let made = mean(&heard(&aircraft, case), speed, Some(&target));
            if round == 0 {
                // As strong in all as at the start: the level is the
                // synthesizer's own, for a recording has none. Set once: set
                // each time, the noise would take the orders' place.
                let k = sum(&mut made.orders.iter().zip(&target).filter(|(_, t)| size(**t) > 0.0).map(|(z, _)| size(*z))) / sum(&mut target.iter().map(|z| size(*z)));
                target.iter_mut().for_each(|z| *z = (z.0 * k, z.1 * k));
            }
            let weight = target.iter().map(|z| size(*z)).sum::<f64>();
            let off = |f: &dyn Fn(Complex, Complex) -> f64| target.iter().zip(&made.orders).filter(|(t, _)| size(**t) > 0.0).map(|(t, m)| size(*t) * f(*t, *m)).sum::<f64>() / weight;
            eprintln!(
                "{name}, round {round}: levels off by {:.1} dB, phases by {:.0} degrees",
                off(&|t, m| (20.0 * (size(m) / size(t)).max(1e-3).log10()).abs()),
                off(&|t, m| { let z = times(m, (t.0, -t.1)); z.1.atan2(z.0).to_degrees().abs() })
            );
            for ((o, t), m) in now.orders.0.iter_mut().zip(&target).zip(&made.orders) {
                if size(*t) == 0.0 {
                    continue;
                }
                // Four fifths of the way, in level and in phase.
                let gain = (size(*t) / size(*m).max(1e-12)).clamp(0.3, 3.0).powf(0.8);
                let turn = times(*t, (m.0, -m.1));
                let (sin, cos) = (0.8 * turn.1.atan2(turn.0)).sin_cos();
                // A silent order starts as the recording has it.
                let z = if o.amplitude() < 1e-3 { (t.0 / size(*t) * 0.01, t.1 / size(*t) * 0.01) } else { (o.cos, -o.sin) };
                *o = tone(times(z, (gain * cos, gain * sin)));
            }
        }
        println!("# {}, {:.0} s: {:.0} % of the orders' power is the same in every cycle", r.video, r.from, 100.0 * target.iter().map(|z| size(*z).powi(2)).sum::<f64>() / target.iter().zip(&real.steady).map(|(z, s)| size(*z).powi(2) / s.max(1e-9)).sum::<f64>());
        println!("[[sound.exhaust.piston.idle]]\n{}{}", table("orders", &now.orders.0), table("swells", &now.swells));
    }
}
