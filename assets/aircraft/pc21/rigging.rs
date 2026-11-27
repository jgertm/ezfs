//! The conditions the PC-21's trims are rigged in, and the rigging tool:
//! `bazelisk run //assets/aircraft/pc21:flight_rig` sets the rudder tab's
//! and the ailerons' neutral and the gain of the automatic rudder trim
//! (flight.toml, `[lateral_trim]`) until the aircraft flies hands off in
//! both, and writes them back.
//!
//! Neither condition is published: the flight manual is not public. The
//! cruise is a transit at 270 KTAS and 15 000 ft, about 60 % torque. The
//! climb is full power at 170 KEAS, among the speeds of best climb
//! (handbook.rs, `CLIMB_SPEEDS`), at 5000 ft. The automatic yaw
//! compensation the brochure names ("A digital power management system
//! and automatic yaw compensation make the PC-21 easy to fly in the
//! circuit") is taken to hold the ball centred at both.

use flightlab::lateral::Rigging;
use flightlab::measure::true_airspeed;
use flightlab::trim::Problem;
use flightlab::{FOOT, KNOT};
use sim::Earth;

pub const CRUISE_ALTITUDE: f64 = 15_000.0 * FOOT;
pub const CLIMB_ALTITUDE: f64 = 5000.0 * FOOT;

pub fn rigging(earth: &Earth) -> Rigging {
    Rigging {
        cruise: Problem::level(CRUISE_ALTITUDE, 270.0 * KNOT),
        climb: Some(Problem::at_throttle(CLIMB_ALTITUDE, true_airspeed(170.0 * KNOT, CLIMB_ALTITUDE, earth), 1.0)),
    }
}

#[allow(dead_code)]
fn main() {
    flightlab::lateral::main(rigging);
}
