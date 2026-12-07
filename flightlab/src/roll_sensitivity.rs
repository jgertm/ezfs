//! Roll sensitivity, speed by speed: the bank reached one second after
//! a step of lateral stick force from wings level, per pound, the
//! measure of MIL-F-8785C 3.3.4.1.3, and the time to bank 90 degrees
//! with each force (its table IXb).
//!
//!     bazelisk run //flightlab:roll_sensitivity -- --flight assets/aircraft/pc21/flight.json
//!
//! For looking at; nothing is built from it.

use clap::Parser;
use flightlab::trim::{Problem, trim};
use flightlab::{Day, FOOT, KNOT, fly, measure};
use sim::controls::{Axis, POUND_FORCE};
use sim::Controls;

#[derive(Parser)]
#[command(about = "Bank in one second per pound of lateral stick force, speed by speed")]
struct Args {
    #[arg(long, default_value = "assets/aircraft/pc21/flight.json")]
    flight: String,
    /// Equivalent airspeeds, kt.
    #[arg(long, default_values_t = [120.0, 160.0, 200.0, 250.0, 300.0])]
    speed: Vec<f64>,
    /// Lateral forces, lbf.
    #[arg(long, default_values_t = [0.5, 1.0, 2.0, 5.0, 10.0, 20.0])]
    force: Vec<f64>,
    /// Pressure altitude, ft, standard day.
    #[arg(long, default_value_t = 10000.0)]
    altitude: f64,
}

fn main() {
    let args = Args::parse();
    let ac = flightlab::load(&args.flight);
    let height = args.altitude * FOOT;
    let day = Day { elevation: height - 1000.0, ..Day::STANDARD };
    let density = sim::atmosphere::air(height, 0.0).density;
    let tas = |keas: f64| keas * KNOT * (sim::atmosphere::SEA_LEVEL_DENSITY / density).sqrt();
    let strength = ac.controls.strength(Axis::Roll) / POUND_FORCE;
    println!("{} at {} ft: bank in 1 s per lbf (deg/lbf), and time to 90 deg (s), for a step of lateral force", ac.name, args.altitude);
    print!(" KEAS ");
    for f in &args.force {
        print!("| {f:5.1} lbf: per lbf  t90 ");
    }
    println!();
    day.earth(|earth| {
        for &keas in &args.speed {
            let t = trim(&ac, earth, &Problem::level(height, tas(keas)));
            if !t.converged {
                println!("{keas:5.0}: no trim");
                continue;
            }
            let base = measure::forces(&ac, &t);
            print!("{keas:5.0} ");
            for &f in &args.force {
                let c = Controls { roll: base.roll + f / strength, ..base };
                let (_, trace) = fly(&ac, earth, t.state, 3.0, 1, |_, _| c);
                let start = trace[0].state.time;
                let bank_at = |x: &flightlab::Sample| x.telemetry.roll.to_degrees();
                let one = trace.iter().find(|x| x.state.time - start >= 1.0).map_or(f64::NAN, bank_at);
                let t90 = trace.iter().find(|x| bank_at(x).abs() >= 90.0).map_or(f64::NAN, |x| x.state.time - start);
                print!("| {:>9.1} {:>9.2} ", one / f, t90);
            }
            println!();
        }
    });
}
