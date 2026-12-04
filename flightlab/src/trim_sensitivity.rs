//! How much the pitch trim moves a steady flight: at each true airspeed,
//! trimmed level hands off, the throttle held where that takes, the
//! steady climb rate and airspeed with the tab moved a little either
//! way. What a step of the cockpit's trim must be fine enough for.
//!
//!     bazelisk run //flightlab:trim_sensitivity -- --flight assets/aircraft/pc21/flight.json --from 120 --to 320 --step 20
//!
//! For each speed: the throttle and tab of level flight, and per 1% of
//! the tab's travel either way (0.01 of `Controls::trim`, central
//! differences of the steady flights at tab +/- `delta`), the steady
//! vertical speed, fpm, and true airspeed, kt. The speeds are trimmed
//! on every core.

use clap::Parser;
use flightlab::{Day, FEET_PER_MINUTE, FOOT, KNOT, trim};

#[derive(Parser)]
#[command(about = "Steady vertical speed and airspeed per 1% of pitch trim, speed by speed")]
struct Args {
    /// The built flight model, a .json file.
    #[arg(long, default_value = "assets/aircraft/c172sp/flight.json")]
    flight: String,
    /// Pressure altitude, ft, standard day.
    #[arg(long, default_value_t = 3000.0)]
    altitude: f64,
    /// Slowest and fastest true airspeed, kt, and the step between.
    #[arg(long, default_value_t = 60.0)]
    from: f64,
    #[arg(long, default_value_t = 120.0)]
    to: f64,
    #[arg(long, default_value_t = 10.0)]
    step: f64,
    /// Flap position, 0 to 1.
    #[arg(long, default_value_t = 0.0)]
    flap: f64,
    /// Tab moved either way for the differences, of its travel.
    #[arg(long, default_value_t = 0.01)]
    delta: f64,
}

struct Row {
    ktas: f64,
    throttle: f64,
    tab: f64,
    fpm_per_percent: f64,
    kt_per_percent: f64,
}

fn main() {
    let args = Args::parse();
    let ac = flightlab::load(&args.flight);
    let height = args.altitude * FOOT;
    let day = Day { elevation: height - 1000.0, ..Day::STANDARD };
    let n = ((args.to - args.from) / args.step).round() as usize + 1;
    let speeds: Vec<f64> = (0..n).map(|i| args.from + i as f64 * args.step).collect();
    let rows: Vec<Option<Row>> = laps::parallel::map(&speeds, |_, &ktas| {
        day.earth(|earth| {
            let level = trim::Problem { flap: args.flap, ..trim::Problem::level(height, ktas * KNOT) };
            let t = trim::trim(&ac, earth, &level);
            if !t.converged {
                return None;
            }
            let at = |tab: f64| {
                let p = trim::Problem {
                    given: [trim::Variable::Throttle, trim::Variable::Pitch],
                    start: trim::Steady { pitch: tab, ..t.steady },
                    ..level
                };
                let s = trim::trim(&ac, earth, &p);
                s.converged.then_some(s.steady)
            };
            let (up, down) = (at(t.steady.pitch + args.delta)?, at(t.steady.pitch - args.delta)?);
            let vs = |s: trim::Steady| s.speed * s.gamma.sin() / FEET_PER_MINUTE;
            let per = 0.01 / (2.0 * args.delta);
            Some(Row {
                ktas,
                throttle: t.steady.throttle,
                tab: t.steady.pitch,
                fpm_per_percent: (vs(up) - vs(down)) * per,
                kt_per_percent: (up.speed - down.speed) / KNOT * per,
            })
        })
    });
    println!("{} at {} ft, flap {}", args.flight, args.altitude, args.flap);
    println!("{:>6} {:>9} {:>8} {:>14} {:>13}", "KTAS", "throttle", "tab", "fpm per 1%", "kt per 1%");
    for (ktas, row) in speeds.iter().zip(rows) {
        match row {
            Some(r) => println!(
                "{:>6.0} {:>9.3} {:>+8.3} {:>+14.1} {:>+13.2}",
                r.ktas, r.throttle, r.tab, r.fpm_per_percent, r.kt_per_percent
            ),
            None => println!("{ktas:>6.0}  no steady flight"),
        }
    }
}
