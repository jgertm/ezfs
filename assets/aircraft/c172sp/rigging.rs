//! Run `bazelisk run //assets/aircraft/c172sp:flight_rig` to set the ground-adjustable rudder tab.
//! The tool adjusts the tab for hands-off cruise and writes the result to `[lateral_trim.rudder]` in `flight.toml`.
//! Use the reference loading and standard atmospheric conditions.
//! Handbook figure 5-8 gives 119 KTAS at 6000 ft, 2600 RPM and 73 % power (see `reference/cruise.toml`).

use flightlab::lateral::Rigging;
use flightlab::trim::Problem;
use flightlab::{FOOT, KNOT};
use sim::Earth;

pub fn rigging(_: &Earth) -> Rigging {
    Rigging {
        cruise: Problem::level_at_engine_speed(6000.0 * FOOT, sim::propulsion::rad_per_s(2600.0), 119.0 * KNOT),
        climb: None,
    }
}

#[allow(dead_code)]
fn main() {
    flightlab::lateral::main(rigging);
}
