//! Run `bazelisk run //assets/aircraft/bf109:flight_rig` to bend the fixed tabs of the ailerons and the rudder.
//! The tool writes the result to `[lateral_trim]` in `flight.toml`.
//! The condition is the most economical cruise of the data sheet, 265 km/h at 1 km (reference/performance.toml).

use flightlab::lateral::Rigging;
use flightlab::trim::Problem;
use sim::Earth;

pub fn rigging(_: &Earth) -> Rigging {
    Rigging {
        cruise: Problem::level(1000.0, 265.0 / 3.6),
        climb: None,
    }
}

#[allow(dead_code)]
fn main() {
    flightlab::lateral::main(rigging);
}
