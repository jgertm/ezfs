//! The speeds an aircraft's flight model gives, for the pilot where its
//! book gives none: `[speeds]` tables whose basis is `model`
//! (assets/aircraft/README.md, "Speeds for the pilot").
//!
//!     model_speeds --flight flight.json --out speeds.json
//!
//! Writes a JSON object of equivalent airspeeds, kt, at the flight
//! model's reference loading, on a standard day:
//!
//! - `best_climb`: the speed of best rate of climb, Vy, at full throttle,
//!   flaps up, at sea level, among whole knots from 1.05 times the stall
//!   flaps up to three times it, or to a jet's (`measure::best_climb`); and
//!   `best_climb_fpm`, that rate;
//! - `stall_clean`, `stall_full`: the stall flaps up and with full flap,
//!   flown as a handbook's is, at 3000 ft (`measure::stall_flown`).
//!
//! A helicopter's has none of them.
//!
//! At these speeds and heights an equivalent airspeed is a calibrated
//! one to well under a knot.

use std::path::PathBuf;

use clap::Parser;
use flightlab::{Day, FEET_PER_MINUTE, FOOT, KNOT, measure};

#[derive(Parser)]
#[command(about = "Works out the speeds an aircraft's flight model gives")]
struct Cli {
    /// The built flight model, flight.json
    #[arg(long)]
    flight: PathBuf,
    /// Where to write the speeds, JSON
    #[arg(long)]
    out: PathBuf,
}

/// The stall, KEAS, flown at 3000 ft with the flap lever at `flap`.
pub fn stall(ac: &sim::Aircraft, flap: f64) -> f64 {
    let height = 3000.0 * FOOT;
    // The ground is far enough below that a T-38A, which sinks in its stall
    // and does not drop its nose, does not reach it first.
    let day = Day { elevation: height - 4000.0, ..Day::STANDARD };
    day.earth(|earth| {
        let steady = measure::stall_speed_steady(ac, earth, height, flap);
        measure::stall_flown(ac, earth, height, flap, 1.3 * steady).0 / KNOT
    })
}

fn main() -> Result<(), String> {
    let cli = Cli::parse();
    let ac = flightlab::load(cli.flight.to_str().ok_or("a path that is not text")?);
    // A helicopter has no stall that sets a speed, and its book gives the rest.
    if ac.helicopter.is_some() {
        return std::fs::write(&cli.out, "{}\n").map_err(|e| format!("{}: {e}", cli.out.display()));
    }
    // The two stalls at once: each is some forty trims, one after another.
    let (stall_clean, stall_full) = std::thread::scope(|scope| {
        let clean = scope.spawn(|| stall(&ac, 0.0));
        let full = scope.spawn(|| stall(&ac, 1.0));
        (clean.join().expect("a stall"), full.join().expect("a stall"))
    });
    laps::lap("stalls");
    let day = Day { elevation: -1000.0, ..Day::STANDARD };
    let (vy, rate) = measure::best_climb(&ac, day, 0.0, 1.05 * stall_clean * KNOT, 3.0 * stall_clean * KNOT).ok_or("no climb trims at full throttle")?;
    laps::lap("best climb");
    let speeds = serde_json::json!({
        "best_climb": vy / KNOT,
        "best_climb_fpm": (rate / FEET_PER_MINUTE).round(),
        "stall_clean": (stall_clean * 10.0).round() / 10.0,
        "stall_full": (stall_full * 10.0).round() / 10.0,
    });
    std::fs::write(&cli.out, speeds.to_string() + "\n").map_err(|e| format!("{}: {e}", cli.out.display()))
}
