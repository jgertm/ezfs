//! Run `bazelisk run //assets/aircraft/pa28:flight_rig` to rig the wings and the rudder for hands-off cruise.
//! The tool writes the result to `[lateral_trim]` in `flight.toml`.
//! Use the reference loading and standard atmospheric conditions.
//! The handbook gives 117 KTAS at 6000 ft and 2470 RPM, 65 % power (see `reference/cruise.toml`).

use flightlab::lateral::Rigging;
use flightlab::trim::Problem;
use flightlab::{FOOT, KNOT};
use sim::Earth;

pub fn rigging(_: &Earth) -> Rigging {
    Rigging {
        cruise: Problem::level_at_engine_speed(6000.0 * FOOT, sim::propulsion::rad_per_s(2470.0), 117.0 * KNOT),
        climb: None,
    }
}

#[allow(dead_code)]
fn main() {
    flightlab::lateral::main(rigging);
}
