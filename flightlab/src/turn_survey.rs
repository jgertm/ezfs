//! Steady turns at high load factor, stick held: whether the bank holds.
//!
//! From level flight at each equivalent airspeed, full power, a scripted
//! pilot rolls to the bank and pulls to the load factor asked, holding
//! both with loops on the stick's forces. Then the forces are frozen
//! where they are, as a pilot's thumb holds a pad's stick, and the bank,
//! roll rate, sideslip, angle of attack and the surfaces are recorded.
//! With `--wobble` the lateral force carries the cross-talk of a thumb
//! pulling a pad's stick back: the direction of the pull wanders a few
//! degrees, through the pad's deadzone and response curve.
//!
//!     bazelisk run //flightlab:turn_survey -- --flight assets/aircraft/pc21/flight.json --speed 200 --speed 250 --speed 300 --g 4 --g 6
//!
//! For looking at; nothing is built from it. `--csv <dir>` writes each
//! flight's record.

use clap::Parser;
use flightlab::trim::{Problem, trim};
use flightlab::{Day, FOOT, KNOT, Loop};
use sim::Controls;

#[derive(Parser)]
#[command(about = "Steady high-g turns with the stick held: the bank's oscillation")]
struct Args {
    /// The built flight model, a .json file.
    #[arg(long, default_value = "assets/aircraft/pc21/flight.json")]
    flight: String,
    /// Equivalent airspeeds, kt.
    #[arg(long, default_values_t = [200.0, 250.0, 300.0])]
    speed: Vec<f64>,
    /// Load factors to pull to.
    #[arg(long, default_values_t = [4.0, 5.0, 6.0])]
    g: Vec<f64>,
    /// Bank, deg (right).
    #[arg(long, default_value_t = 70.0)]
    bank: f64,
    /// Pressure altitude, ft, standard day.
    #[arg(long, default_value_t = 10000.0)]
    altitude: f64,
    /// Seconds to roll in and settle before the stick is frozen.
    #[arg(long, default_value_t = 5.0)]
    settle: f64,
    /// Seconds recorded with the stick frozen.
    #[arg(long, default_value_t = 8.0)]
    hold: f64,
    /// Add a pad thumb's lateral cross-talk while pulling: the pull's
    /// direction wanders by this many degrees, rms.
    #[arg(long, default_value_t = 0.0)]
    wobble: f64,
    /// Pull this fraction of the pilot's strength instead of flying to
    /// a load factor (forces only): 1 is a full pull, as a pad's stick
    /// held fully back.
    #[arg(long)]
    pull: Option<f64>,
    /// A rudder pulse of this fraction for a quarter second, a second
    /// after the stick is frozen, to excite the Dutch roll; the period
    /// and damping are then those of the yaw rate's swing.
    #[arg(long)]
    pulse: Option<f64>,
    /// Fly by position (`Controls::by_position`): the stick held where
    /// it is, as a hand on a real stick holds it, not a force.
    #[arg(long)]
    position: bool,
    /// Write each flight's record here as CSV.
    #[arg(long)]
    csv: Option<String>,
}

/// A pad's stick deflected by `along` (back, positive) and `across`
/// (right), shaped as the input layer shapes it: round deadzone, then
/// the response curve (`input::gamepad::stick`).
fn pad(along: f64, across: f64) -> (f64, f64) {
    const DEADZONE: f64 = 0.12;
    const EXPO: f64 = 0.3;
    let deflection = along.hypot(across);
    let rest = ((deflection - DEADZONE) / (1.0 - DEADZONE)).max(0.0);
    if rest == 0.0 {
        return (0.0, 0.0);
    }
    let shaped = (EXPO * rest.min(1.0).powi(3) + (1.0 - EXPO) * rest.min(1.0)) * rest.max(1.0);
    ((along / deflection * shaped).clamp(-1.0, 1.0), (across / deflection * shaped).clamp(-1.0, 1.0))
}

/// The inverse of `pad` along one axis: the deflection that gives `force`.
fn unpad(force: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if pad(mid, 0.0).0 < force.abs() { lo = mid } else { hi = mid }
    }
    0.5 * (lo + hi) * force.signum()
}

struct Row {
    t: f64,
    bank: f64,
    p: f64,
    r: f64,
    beta: f64,
    alpha: f64,
    n: f64,
    ias: f64,
    aileron: f64,
    rudder: f64,
    elevator: f64,
    roll_force: f64,
    pitch_force: f64,
    attached: f64,
}

fn main() {
    let args = Args::parse();
    let ac = flightlab::load(&args.flight);
    let height = args.altitude * FOOT;
    let day = Day { elevation: height - 1000.0, ..Day::STANDARD };
    let density = sim::atmosphere::air(height, 0.0).density;
    let tas = |keas: f64| keas * KNOT * (sim::atmosphere::SEA_LEVEL_DENSITY / density).sqrt();
    let bank = args.bank.to_radians();
    println!("{} at {} ft, bank {} deg, stick frozen after {} s, wobble {} deg rms", ac.name, args.altitude, args.bank, args.settle, args.wobble);
    println!(" KEAS    g |  n held  IAS end | bank mean  p-p  | p rms  p-p deg/s | beta p-p | alpha mean p-p | ail p-p deg | attached min | period zeta");
    day.earth(|earth| {
        for &keas in &args.speed {
            let t = trim(&ac, earth, &Problem::at_throttle(height, tas(keas), 1.0));
            if !t.converged {
                println!("{keas:5.0}: no trim");
                continue;
            }
            for &g in &args.g {
                let base = flightlab::measure::forces(&ac, &t);
                let mut roll = Loop::new(2.0, 0.5, -0.6, (-1.0, 1.0));
                let mut pitch = Loop::new(0.15, 0.4, 0.0, (-1.0, 1.0));
                pitch.sum = base.pitch;
                let base = Controls { by_position: args.position, pitch: if args.position { 0.0 } else { base.pitch }, ..base };
                pitch.sum = base.pitch;
                roll.sum = base.roll;
                let mut frozen: Option<(f64, f64)> = None;
                // The outputs over the last half second of settling: what is frozen.
                let (mut sum_p, mut sum_r, mut count) = (0.0, 0.0, 0.0);
                let mut rows: Vec<Row> = Vec::new();
                let mut last_n = 1.0;
                let mut s = t.state;
                let steps = ((args.settle + args.hold) / sim::DT).round() as usize;
                for i in 0..steps {
                    let tel = sim::telemetry(&ac, earth, &s);
                    let time = s.time - t.state.time;
                    let c = if time < args.settle {
                        // Roll in over the first two seconds, pull with it.
                        let ramp = (time / 2.0).min(1.0);
                        let want_bank = bank * ramp;
                        let want_n = 1.0 + (g - 1.0) * ramp;
                        let r = roll.output(want_bank - tel.roll, s.omega.x);
                        let p = match args.pull {
                            Some(f) => base.pitch + (f - base.pitch) * ramp,
                            None => pitch.output(want_n - last_n, 0.0),
                        };
                        if time > args.settle - 0.5 {
                            sum_p += p;
                            sum_r += r;
                            count += 1.0;
                        }
                        Controls { roll: r, pitch: p, ..base }
                    } else {
                        let (p0, r0) = *frozen.get_or_insert_with(|| {
                            (sum_p / count, sum_r / count)
                        });
                        let kick = match args.pulse {
                            Some(f) if (args.settle + 1.0..args.settle + 1.25).contains(&time) => f,
                            _ => 0.0,
                        };
                        if args.wobble > 0.0 {
                            // The thumb's direction wanders: a sum of a
                            // few incommensurate sines, a pad's jitter.
                            let w = args.wobble.to_radians() * std::f64::consts::SQRT_2 / 3.0_f64.sqrt();
                            let angle = w * ((2.1 * time).sin() + (5.3 * time + 1.0).sin() + (0.7 * time + 2.0).sin());
                            let d = unpad(p0).abs().max(unpad(r0).abs().hypot(unpad(p0)));
                            let heading = unpad(r0).atan2(unpad(p0)) + angle;
                            let (pp, rr) = pad(d * heading.cos(), d * heading.sin());
                            Controls { roll: rr, pitch: pp, ..base }
                        } else {
                            Controls { roll: r0, pitch: p0, yaw: base.yaw + kick, ..base }
                        }
                    };
                    let rates = sim::dynamics::rates(&ac, earth, &s, &c);
                    last_n = rates.load_factor();
                    if i % 5 == 0 {
                        rows.push(Row {
                            t: s.time - t.state.time,
                            bank: tel.roll.to_degrees(),
                            p: s.omega.x.to_degrees(),
                            r: s.omega.z.to_degrees(),
                            beta: tel.beta.to_degrees(),
                            alpha: tel.alpha.to_degrees(),
                            n: last_n,
                            ias: tel.ias / KNOT,
                            aileron: s.aileron.to_degrees(),
                            rudder: s.rudder.to_degrees(),
                            elevator: s.elevator.to_degrees(),
                            roll_force: c.roll,
                            pitch_force: c.pitch,
                            attached: tel.attached,
                        });
                    }
                    s = sim::step(&ac, earth, &s, &c, sim::DT);
                }
                let from = args.settle + if args.pulse.is_some() { 1.25 } else { 1.0 };
                let held: Vec<&Row> = rows.iter().filter(|r| r.t >= from).collect();
                let range = |f: &dyn Fn(&Row) -> f64| {
                    let v: Vec<f64> = held.iter().map(|r| f(r)).collect();
                    let lo = v.iter().cloned().fold(f64::MAX, f64::min);
                    let hi = v.iter().cloned().fold(f64::MIN, f64::max);
                    let mean = v.iter().sum::<f64>() / v.len() as f64;
                    let rms = (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
                    (mean, hi - lo, rms, lo)
                };
                let (nm, _, _, _) = range(&|r| r.n);
                let (bm, bpp, _, _) = range(&|r| r.bank);
                let (_, ppp, prms, _) = range(&|r| r.p);
                let (_, betapp, _, _) = range(&|r| r.beta);
                let (am, app, _, _) = range(&|r| r.alpha);
                let (_, ailpp, _, _) = range(&|r| r.aileron);
                let (_, _, _, attmin) = range(&|r| r.attached);
                let times: Vec<f64> = held.iter().map(|r| r.t).collect();
                let ps: Vec<f64> = held.iter().map(|r| if args.pulse.is_some() { r.r } else { r.p }).collect();
                let pmean = ps.iter().sum::<f64>() / ps.len() as f64;
                let osc = flightlab::measure::oscillation(&times, &ps, pmean);
                println!(
                    "{keas:5.0} {g:4.1} | {nm:6.2} {:7.1} | {bm:8.1} {bpp:5.1} | {prms:5.1} {ppp:6.1} | {betapp:7.2} | {am:5.1} {app:5.2} | {ailpp:6.2} | {attmin:5.2} | {}",
                    held.last().map_or(0.0, |r| r.ias),
                    osc.map_or("-".to_string(), |(period, zeta)| format!("{period:.2} s {zeta:+.2}")),
                );
                if let Some(dir) = &args.csv {
                    std::fs::create_dir_all(dir).unwrap();
                    let path = format!("{dir}/turn_{keas:.0}_{g:.1}_w{:.0}{}.csv", args.wobble, if args.position { "_pos" } else { "" });
                    let mut out = String::from("t,bank,p,r,beta,alpha,n,ias,aileron,rudder,elevator,roll_force,pitch_force,attached\n");
                    for r in &rows {
                        out += &format!("{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.2},{:.3},{:.3},{:.3},{:.4},{:.4},{:.3}\n", r.t, r.bank, r.p, r.r, r.beta, r.alpha, r.n, r.ias, r.aileron, r.rudder, r.elevator, r.roll_force, r.pitch_force, r.attached);
                    }
                    std::fs::write(path, out).unwrap();
                }
            }
        }
    });
}
