//! Run `bazelisk run //assets/aircraft/sr22:flight_rig` to rig the wings and the rudder for hands-off cruise.
//! The tool writes the result to `[lateral_trim]` in `flight.toml`.
//! Use the reference loading and standard atmospheric conditions.
//! The handbook gives 172 KTAS at 8000 ft and 2500 RPM, 66 % power (see `reference/cruise.toml`).

use flightlab::lateral::Rigging;
use flightlab::trim::Problem;
use flightlab::{FOOT, KNOT};
use sim::Earth;

pub fn rigging(_: &Earth) -> Rigging {
    Rigging {
        cruise: Problem::level(8000.0 * FOOT, 172.0 * KNOT),
        climb: None,
    }
}

#[allow(dead_code)]
fn main() {
    flightlab::lateral::main(rigging);
}
