//! What the pilot's full inputs do, speed by speed: trimmed level at
//! each equivalent airspeed, then a full pull held for three seconds
//! (the most load factor reached, and how soon nine tenths of it), and
//! a full roll held from wings level (the steadiest roll rate in the
//! first two seconds).
//!
//!     bazelisk run //flightlab:controls_survey -- --flight assets/aircraft/pc21/flight.json --speed 150 --speed 250 --speed 320
//!
//! For looking at, before and after a change to the controls; nothing
//! is built from it.

use clap::Parser;
use flightlab::trim::{Problem, trim};
use flightlab::{Day, FOOT, KNOT, measure};
use sim::controls::POUND_FORCE;

#[derive(Parser)]
#[command(about = "Load factor and roll rate from the pilot's full inputs, speed by speed")]
struct Args {
    /// The built flight model, a .json file.
    #[arg(long, default_value = "assets/aircraft/c172sp/flight.json")]
    flight: String,
    /// Equivalent airspeeds, kt.
    #[arg(long, default_values_t = [60.0, 100.0, 140.0])]
    speed: Vec<f64>,
    /// Flap position, 0 to 1.
    #[arg(long, default_value_t = 0.0)]
    flap: f64,
    /// Pressure altitude, ft, standard day.
    #[arg(long, default_value_t = 1000.0)]
    altitude: f64,
    /// Trim at this throttle, climbing or descending, rather than level.
    #[arg(long)]
    throttle: Option<f64>,
}

fn main() {
    let args = Args::parse();
    let ac = flightlab::load(&args.flight);
    let height = args.altitude * FOOT;
    let day = Day { elevation: height - 1000.0, ..Day::STANDARD };
    let density = sim::atmosphere::air(height, 0.0).density;
    let tas = |keas: f64| keas * KNOT * (sim::atmosphere::SEA_LEVEL_DENSITY / density).sqrt();
    println!("{} at {} ft", ac.name, args.altitude);
    day.earth(|earth| {
        for &keas in &args.speed {
            // Level if the engine can hold it there; otherwise a steady
            // climb or dive at a fixed throttle.
            let throttles = match args.throttle {
                Some(x) => vec![Some(x)],
                None => vec![None, Some(1.0), Some(0.5), Some(0.0)],
            };
            let mut problem = None;
            let t = throttles
                .into_iter()
                .map(|throttle| {
                    let p = Problem { flap: args.flap, ..match throttle {
                        None => Problem::level(height, tas(keas)),
                        Some(x) => Problem::at_throttle(height, tas(keas), x),
                    }};
                    problem = Some(p);
                    trim(&ac, earth, &p)
                })
                .inspect(|t| {
                    if !t.converged {
                        println!("        (no trim: residual {:.2e}, tab {:+.3}, throttle {:.3}, aileron {:+.3}, rudder {:+.3}, beta {:+.2} deg)", t.residual, t.steady.pitch, t.steady.throttle, t.steady.aileron, t.steady.rudder, t.steady.beta.to_degrees());
                    }
                })
                .find(|t| t.converged);
            if t.as_ref().is_some_and(|t| t.steady.gamma != 0.0) {
                let l = trim(&ac, earth, &Problem { flap: args.flap, ..Problem::level(height, tas(keas)) });
                println!("        (level: residual {:.2e}, tab {:+.3}, throttle {:.3})", l.residual, l.steady.pitch, l.steady.throttle);
            }
            let Some(t) = t else {
                let l = trim(&ac, earth, &Problem { flap: args.flap, ..Problem::level(height, tas(keas)) });
                println!("{keas:5.0} KEAS: no trim; level gets to {:.2e} with tab {:+.3}, throttle {:.3}, alpha {:+.2} deg", l.residual, l.steady.pitch, l.steady.throttle, l.steady.alpha.to_degrees());
                continue;
            };
            let (most, soon) = measure::pull(&ac, earth, &t, 1.0, 3.0);
            let per_g = measure::force_per_g(&ac, earth, &t, 0.1) / POUND_FORCE;
            let rate = measure::roll_rate(&ac, earth, &t, 1.0);
            let slip = measure::pedal_sideslip(&ac, earth, &t, 1.0, 4.0);
            println!("       trim beta {:+.2} deg, yaw force {:+.3}, flap {:.2}, gear {:.2}, throttle {:.3}, path {:+.1} deg", t.steady.beta.to_degrees(), measure::forces(&ac, &t).yaw, t.state.flap, t.state.gear, t.controls.throttle, t.steady.gamma.to_degrees());
            println!("       roll force 0.05/0.10: peak rate {:.1}/{:.1} deg/s", measure::roll_rate(&ac, earth, &t, 0.05), measure::roll_rate(&ac, earth, &t, 0.1));
            for input in [0.0, -0.05, 0.05, 0.1] {
                let slips = [2.0, 4.0, 8.0].map(|seconds| measure::pedal_sideslip(&ac, earth, &t, input, seconds));
                println!("       pedal {input:+.2}: beta at 2/4/8 s {slips:+.2?} deg");
            }
            // The stick force 10 % either side of the speed, the trim
            // tab and throttle left: lbf per knot, a pull positive.
            let gradient = match (problem.map(|p| measure::force_off_trim(&ac, earth, &p, &t, 0.9 * keas * KNOT)), problem.map(|p| measure::force_off_trim(&ac, earth, &p, &t, 1.1 * keas * KNOT))) {
                (Some(Some(slow)), Some(Some(fast))) => (fast - slow) / POUND_FORCE / (0.2 * keas),
                _ => f64::NAN,
            };
            println!(
                "{keas:5.0} KEAS: full pull {most:5.2} g ({soon:.2} s to 90 %), {per_g:5.1} lbf/g; full roll {rate:6.1} deg/s; full pedal {slip:+5.1} deg; {gradient:+.3} lbf/kt; elevator {:+.2} deg, path {:+.1} deg",
                t.state.elevator.to_degrees(),
                t.steady.gamma.to_degrees()
            );
        }
    });
}
