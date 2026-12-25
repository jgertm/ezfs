//! What a trimmed flight asks of the pilot's feet and aileron hand, speed by
//! speed, and which part of the aircraft makes the moments behind it.
//!
//!     bazelisk run //flightlab:lateral_survey -- --flight assets/aircraft/f4u/flight.json --from 95 --to 300 --step 20 --throttle 1
//!
//! `--set` changes a value of the flight model first, by its JSON pointer:
//! `--set /propeller/fin_swirl=1`. For looking at; nothing is built from it.

use clap::Parser;
use flightlab::lateral::{Rigging, breakdown, hands_off, held, rig, untrimmed};
use flightlab::measure::true_airspeed;
use flightlab::trim::{Problem, trim};
use flightlab::{Day, FOOT, KNOT};
use sim::Controls;

#[derive(Parser)]
#[command(about = "Rudder, sideslip and aileron of trimmed flights, and the moments by source")]
struct Args {
    /// The built flight model, a .json file.
    #[arg(long)]
    flight: String,
    /// Equivalent airspeeds, kt.
    #[arg(long, default_value_t = 100.0)]
    from: f64,
    #[arg(long, default_value_t = 200.0)]
    to: f64,
    #[arg(long, default_value_t = 20.0)]
    step: f64,
    #[arg(long, default_value_t = 5000.0)]
    altitude_ft: f64,
    /// Climb or descend at this throttle; level flight if left out.
    #[arg(long)]
    throttle: Option<f64>,
    #[arg(long, default_value_t = 0.0)]
    flap: f64,
    /// kg; the reference loading's if left out.
    #[arg(long)]
    kg: Option<f64>,
    /// Seconds to fly on with hands and feet off.
    #[arg(long, default_value_t = 20.0)]
    seconds: f64,
    /// A value of the flight model to change, `/json/pointer=number`.
    #[arg(long)]
    set: Vec<String>,
    /// Rig it first to fly hands off in level flight at this true airspeed,
    /// kt, and at `--rig-ft`.
    #[arg(long)]
    rig_ktas: Option<f64>,
    #[arg(long, default_value_t = 6000.0)]
    rig_ft: f64,
}

fn main() {
    let args = Args::parse();
    let text = std::fs::read_to_string(&args.flight).expect("the flight model");
    let mut json: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    for set in &args.set {
        let (at, value) = set.split_once('=').expect("pointer=number");
        *json.pointer_mut(at).unwrap_or_else(|| panic!("no {at}")) = serde_json::from_str(value).expect("a JSON value");
    }
    let built = sim::Aircraft::from_json(&json.to_string()).expect("an aircraft");
    let ac = args.kg.map_or(built.clone(), |kg| built.loaded(kg, 0.0));
    let ac = args.rig_ktas.map_or(ac.clone(), |knots| {
        let cruise = Problem::level(args.rig_ft * FOOT, knots * KNOT);
        Day::STANDARD.earth(|earth| rig(&ac, earth, &Rigging { cruise, climb: None }))
    });
    let height = args.altitude_ft * FOOT;
    println!("  KEAS throttle  power |  rudder    slip aileron (deg, right +) | hands off: roll rate, bank after {} s | yaw, 1e-4 of q S b: torque p-factor   thrust   swirl airframe | roll: torque   swirl airframe", args.seconds);
    Day::STANDARD.earth(|earth| {
        let count = ((args.to - args.from) / args.step + 1.0001) as usize;
        for knots in (0..count).map(|i| args.from + args.step * i as f64) {
            let speed = true_airspeed(knots * KNOT, height, earth);
            let p = match args.throttle {
                None => Problem::level(height, speed),
                Some(x) => Problem::at_throttle(height, speed, x),
            };
            let p = Problem { flap: args.flap, ..p };
            let t = trim(&ac, earth, &p);
            if !t.converged {
                println!("{knots:6.0} no trim");
                continue;
            }
            let e = sim::rates(&ac, earth, &t.state, &t.controls).evaluation;
            let surface = |input: sim::aircraft::Input| e.inputs[input as usize];
            let rudder = -surface(sim::aircraft::Input::Rudder) * ac.rudder_travel.to_degrees();
            let aileron = surface(sim::aircraft::Input::Aileron) * ac.aileron_travel.to_degrees();
            let free = Controls { roll: 0.0, yaw: 0.0, by_position: false, ..t.controls };
            let h = hands_off(&ac, earth, &t.state, &free, args.seconds);
            let (s, c) = untrimmed(&ac, earth, &p, &t);
            let m = breakdown(&ac, earth, &s, &c);
            let q = sim::aero::air_at(ac, earth, &t.state, &sim::geodesy::local(t.state.pos)).qbar;
            let k = 1e4 / (q * ac.wing_area * ac.wing_span);
            let (hold_aileron, hold_rudder) = held(&ac, earth, &t);
            println!(
                "{knots:6.0} {:8.2} {:6.0} | {rudder:7.2} {:7.2} {aileron:7.2}  (held {:6.2} {:6.2}) | {:7.2} deg/s {:7.1} deg | {:7.1} {:8.1} {:8.1} {:7.1} {:8.1} | {:7.1} {:7.1} {:8.1}",
                t.steady.throttle,
                e.engine_torque * t.state.engine_speed / 1000.0,
                t.steady.beta.to_degrees(),
                hold_aileron * ac.aileron_travel.to_degrees(),
                hold_rudder * ac.rudder_travel.to_degrees(),
                h.early_roll_rate.to_degrees(),
                h.bank.to_degrees(),
                m.torque.z * k, m.p_factor.z * k, m.thrust_line.z * k, m.swirl.z * k, m.airframe.z * k,
                m.torque.x * k, m.swirl.x * k, m.airframe.x * k,
            );
        }
    });
}
