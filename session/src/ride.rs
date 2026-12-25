//! Rides through the weather, to chart: flies an aircraft hands off or on
//! the autopilot over a plain, and writes what the pilot feels, one line
//! a frame, as CSV.
//!
//!     bazelisk run //session:ride -- --turbulence moderate > ride.csv

use clap::Parser;
use session::flight::{self, Flight};
use session::pilot::{FRAME, World, frame, see};
use sim::atmosphere::{Turbulence, Weather};
use sim::{Aircraft, Earth};

const KNOT: f64 = 1852.0 / 3600.0;
const FOOT: f64 = 0.3048;

#[derive(Parser)]
#[command(about = "Fly through the weather and write the ride as CSV")]
struct Args {
    /// The built flight model file.
    #[arg(long, default_value = "assets/aircraft/c172sp/flight.json")]
    flight: String,
    #[arg(long, default_value = "assets/airports/kpao.runways.json")]
    airport: String,
    /// `still` for the uniform wind, or auto, off, light, moderate, severe.
    #[arg(long, default_value = "auto")]
    turbulence: String,
    /// The wind, degrees from the right of the nose, and knots.
    #[arg(long, default_value_t = 30.0)]
    from: f64,
    #[arg(long, default_value_t = 10.0)]
    wind: f64,
    /// Feet above the ground, and true airspeed in knots.
    #[arg(long, default_value_t = 1500.0)]
    height: f64,
    #[arg(long, default_value_t = 105.0)]
    speed: f64,
    #[arg(long, default_value_t = 60.0)]
    seconds: f64,
    /// Seconds since 1970, UTC: 2026-04-20, 14:00 in Palo Alto.
    #[arg(long, default_value_t = 1_776_718_800.0)]
    utc: f64,
    #[arg(long)]
    autopilot: bool,
}

fn main() {
    let args = Args::parse();
    let read = |path: &str| std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let ac = Aircraft::from_json(&read(&args.flight)).expect("a flight model");
    let site = session::airport::Airport::from_json(&read(&args.airport)).expect("an airport").site("31").expect("a runway");
    let still = args.turbulence == "still";
    let turbulence = if still { Turbulence::Off } else { Turbulence::from_id(&args.turbulence).expect("a turbulence") };
    let wind = Weather::wind_from(site.heading + args.from.to_radians(), args.wind * KNOT);
    let earth = Earth { ground: &|_, _| 5.0, weather: Weather { wind, turbulence, ..Weather::STANDARD }, utc: (!still).then_some(args.utc), ..Earth::SMOOTH };
    let t = flightlab::trim::trim(&ac, &Earth::SMOOTH, &flightlab::trim::Problem::level(args.height * FOOT, args.speed * KNOT));
    assert!(t.converged, "no level trim");
    let state = sim::State { vel: t.state.vel + earth.wind(t.state.pos), ..t.state };
    let start = Flight { state, controls: flightlab::measure::forces(&ac, &t), utc: args.utc, ..Flight::in_air(&ac, &earth, &site) };
    let world = World { aircraft: &ac, earth: &earth, site: &site };
    let start = if args.autopilot { flight::apply(&ac, &earth, &site, &start, input::Command::ToggleAutopilot) } else { start };
    println!("time,load,bank,pitch,heading,airspeed,altitude,climb");
    let hands_off = input::Keys::new();
    (0..(args.seconds / FRAME) as usize).fold(start, |f, i| {
        let t = see(&world, &f).telemetry;
        println!(
            "{:.3},{:.4},{:.3},{:.3},{:.3},{:.2},{:.1},{:.0}",
            i as f64 * FRAME,
            f.state.load_factor,
            t.roll.to_degrees(),
            t.pitch.to_degrees(),
            t.heading.to_degrees(),
            t.ias / KNOT,
            t.altitude / FOOT,
            t.vertical_speed / FOOT * 60.0
        );
        frame(&world, &f, &hands_off)
    });
}
