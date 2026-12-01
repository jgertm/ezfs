//! The 172S hands off: rigged for cruise, it flies there with the
//! wheel and pedals free; away from it the propeller's tendencies are
//! left for the pilot, as in the real airplane, which has no aileron or
//! rudder trim in the cockpit.
//!
//! **Tolerances.** At the rigging condition the tab and the wings'
//! rigging are set to the trim solver's accuracy, so what is left is the
//! slow spiral mode working on a residual of a part in ten thousand.
//! Over five minutes the bank is held to 1 degree, a tenth of the first
//! mark of the attitude indicator, and the heading to 5 degrees, a
//! degree a minute: a bank of a tenth of a degree turns a fast aircraft
//! that much, and a pilot sees it only on the heading indicator, after
//! minutes.

#[path = "rigging.rs"]
mod rigging;

use flightlab::lateral::{breakdown, hands_off, held, untrimmed};
use flightlab::measure::true_airspeed;
use flightlab::trim::{Problem, trim};
use flightlab::{Day, KNOT};
use sim::{Aircraft, Controls};

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/c172sp/flight.json")
}

#[test]
fn rigged_for_cruise_it_flies_hands_off_for_five_minutes() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let t = trim(&ac, earth, &rigging::rigging(earth).cruise);
        assert!(t.converged);
        // The rigging is in the flight model: nothing is held.
        let (aileron, rudder) = held(&ac, earth, &t);
        assert!(aileron.abs() < 1e-3 && rudder.abs() < 1e-3, "holding {aileron} aileron, {rudder} rudder");
        assert!(t.state.stick.length() < 0.1, "holding {} N", t.state.stick);
        let free = Controls { roll: 0.0, yaw: 0.0, by_position: false, ..t.controls };
        let h = hands_off(&ac, earth, &t.state, &free, 300.0);
        assert!(h.most_bank < 1f64.to_radians(), "banked {} degrees", h.most_bank.to_degrees());
        assert!(h.heading_change.abs() < 5f64.to_radians(), "turned {} degrees", h.heading_change.to_degrees());
    });
}

#[test]
fn at_full_power_in_the_climb_it_wants_right_rudder_and_rolls_left_without() {
    // Every 172 pilot is taught it, and the FAA's Airplane Flying
    // Handbook (FAA-H-8083-3C, chapter 3, "left-turning tendencies")
    // explains it: at full power and low speed the slipstream's swirl on
    // the fin, the down-going blade's thrust and the engine's torque turn
    // and roll the airplane left, and the pilot holds right rudder, with
    // "light" pressure on a 172. No figure is published: right rudder of
    // 1 to 6 degrees (of 17.7), and without it a roll to the left at 0.5
    // to 5 degrees a second, are what that is taken to mean.
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let p = Problem::at_throttle(1500.0, true_airspeed(74.0 * KNOT, 1500.0, earth), 1.0);
        let t = trim(&ac, earth, &p);
        assert!(t.converged);
        let degrees = t.steady.rudder * ac.rudder_travel.to_degrees();
        assert!((1.0..6.0).contains(&degrees), "right rudder of {degrees} degrees");
        let free = Controls { roll: 0.0, yaw: 0.0, by_position: false, ..t.controls };
        let h = hands_off(&ac, earth, &t.state, &free, 10.0);
        let rate = h.early_roll_rate.to_degrees();
        assert!((-5.0..-0.5).contains(&rate), "rolls at {rate} degrees a second");
        // Where it comes from: with the controls centred and no
        // sideslip, the torque rolls it left, and the swirl on the fin and
        // the P-factor yaw it left.
        let (s, c) = untrimmed(&ac, earth, &p, &t);
        let m = breakdown(&ac, earth, &s, &c);
        assert!(m.torque.x < 0.0 && m.swirl.z < 0.0 && m.p_factor.z < 0.0, "{m:?}");
    });
}
