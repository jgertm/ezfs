//! The condition the 172S's rudder tab is rigged in, and the rigging
//! tool: `bazelisk run //assets/aircraft/c172sp:flight_rig` bends the tab
//! (flight.toml, `[lateral_trim.rudder]`) until the aircraft flies hands
//! off there, and writes the setting back.
//!
//! A ground adjustable tab is set for the cruise the aircraft spends its
//! time in. This is the handbook's cruise at 6000 ft, 2600 RPM on a
//! standard day, 73 % power and 119 KTAS (figure 5-8, reference/
//! cruise.toml), at the reference loading.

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
