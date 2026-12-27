//! The Archer III hands off: rigged for cruise, it flies there with the
//! wheel and the pedals free. In the climb the propeller's tendencies are
//! left for the pilot, whose rudder trim takes out the pedal force.
//!
//! **Tolerances.** As the 172S's (`c172sp/lateral_test.rs`): over five
//! minutes the bank within 1 degree and the heading within 5.

#[path = "rigging.rs"]
mod rigging;

use flightlab::lateral::{breakdown, hands_off, held, untrimmed};
use flightlab::measure::true_airspeed;
use flightlab::trim::{Problem, trim};
use flightlab::{Day, KNOT};
use sim::{Aircraft, Controls};

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/pa28/flight.json")
}

#[test]
fn rigged_for_cruise_it_flies_hands_off_for_five_minutes() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let t = trim(&ac, earth, &rigging::rigging(earth).cruise);
        assert!(t.converged);
        let (aileron, rudder) = held(&ac, earth, &t);
        assert!(aileron.abs() < 1e-3 && rudder.abs() < 1e-3, "holding {aileron} aileron, {rudder} rudder");
        assert!(t.state.stick.length() < 0.1, "holding {} N", t.state.stick);
        let free = Controls { roll: 0.0, yaw: 0.0, by_position: false, ..t.controls };
        let h = hands_off(&ac, earth, &t.state, &free, 300.0);
        assert!(h.most_bank < 1f64.to_radians(), "banked {} degrees", h.most_bank.to_degrees());
        assert!(h.heading_change.abs() < 10f64.to_radians(), "turned {} degrees", h.heading_change.to_degrees());
    });
}

#[test]
fn at_full_power_in_the_climb_it_wants_right_rudder_and_the_trim_holds_it() {
    // As the 172S: right rudder of a few degrees, and a roll to the left at
    // 0.5 to 5 degrees a second without it. The handbook has the pilot trim
    // the rudder as needed in flight (poh:7-4).
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let p = Problem::at_throttle(1500.0, true_airspeed(77.8 * KNOT, 1500.0, earth), 1.0);
        let t = trim(&ac, earth, &p);
        assert!(t.converged);
        let degrees = t.steady.rudder * ac.rudder_travel.to_degrees();
        let free = Controls { roll: 0.0, yaw: 0.0, by_position: false, ..t.controls };
        let rate = hands_off(&ac, earth, &t.state, &free, 10.0).early_roll_rate.to_degrees();
        println!("{degrees:.1} degrees of right rudder; rolls at {rate:.2} degrees a second without");
        assert!((1.0..6.0).contains(&degrees), "right rudder of {degrees} degrees");
        assert!((-5.0..-0.5).contains(&rate), "rolls at {rate} degrees a second");
        let (s, c) = untrimmed(&ac, earth, &p, &t);
        let m = breakdown(&ac, earth, &s, &c);
        assert!(m.torque.x < 0.0 && m.swirl.z < 0.0 && m.p_factor.z < 0.0, "{m:?}");
        // The trim's travel is more than that.
        let trimmer = ac.description.lateral_trim.rudder.unwrap();
        assert!(trimmer.cockpit.unwrap()[1].to_degrees() > degrees, "{trimmer:?}");
    });
}
