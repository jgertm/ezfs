//! The 172S's controls under the pilot's force (`sim::controls`): what
//! a pull, a turn of the wheel and a push on a pedal do at each speed.
//!
//! **Sources.** No measurement of a 172's control forces was found.
//! What there is:
//!
//! - E. Kolano, "Flight control forces", AOPA Flight Training, March
//!   1999: the 172's "stick force per G is more than 20 lb/G", and about
//!   40 lb at three g.
//! - M. R. Barber, C. K. Jones, T. R. Sisk and F. W. Haise, "An
//!   evaluation of the handling qualities of seven general-aviation
//!   aircraft", NASA TN D-3726, 1966 (light twins and singles with
//!   wheels, not the 172): stick-force gradients "approximately 35
//!   pounds per g at forward center of gravity and 19 pounds per g at
//!   aft"; MIL-F-8785B Class II-L allows 16 to 43 lb/g for a limit load
//!   factor of 3.8; and "the gradients did not vary significantly with
//!   airspeed".
//! - 14 CFR part 23 (amendment 23-50) as the 172 was certified to meet
//!   it: 23.143(c), at most 75 lb of pull with two hands, 50 lb to turn
//!   the wheel and 150 on a pedal; 23.155(a), at least W/100 (25.5 lb at
//!   2550 lb) to reach the limit load factor, 3.8; 23.173(a) and (c), a
//!   pull to fly slower than trimmed and a push to fly faster, "clearly
//!   perceptible", over 23.175(b)'s 40 knots either side in cruise; and
//!   23.173(b), let go, the speed comes back within 10 % of the trim's.
//!
//! The wheel's travel, which sets the forces, is estimated (flight.toml),
//! so these check that estimate against the figures above.

use flightlab::measure;
use flightlab::trim::{Problem, Trimmed, trim};
use flightlab::{Day, KNOT};
use sim::controls::{Axis, POUND_FORCE};
use sim::{Aircraft, Earth};

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/c172sp/flight.json")
}

/// Height the manoeuvres are flown at, m, over ground at sea level.
const ALTITUDE: f64 = 1500.0;

/// The handbook's manoeuvring speed at 2550 lb and its never-exceed
/// speed, KCAS (figure 2-1).
const VA: f64 = 102.0;
const VNE: f64 = 160.0;

/// Steady flight at an equivalent airspeed, kt: level if the engine can
/// hold it there, otherwise descending with the throttle at three
/// quarters.
fn steady(ac: &Aircraft, earth: &Earth, kt: f64) -> Trimmed {
    let speed = measure::true_airspeed(kt * KNOT, ALTITUDE, earth);
    let level = trim(ac, earth, &Problem::level(ALTITUDE, speed));
    if level.converged {
        return level;
    }
    let t = measure::climb(ac, earth, ALTITUDE, kt * KNOT, 0.75, 0.0);
    assert!(t.converged, "no trim at {kt} KEAS");
    t
}

#[test]
fn a_pull_of_about_twenty_five_pounds_a_g_and_the_limit_load_within_two_hands() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        for kt in [VA, 120.0] {
            let t = steady(&ac, earth, kt);
            let per_g = measure::force_per_g(&ac, earth, &t, 0.1) / POUND_FORCE;
            println!("{kt} KEAS: {per_g:.1} lbf/g");
            // Kolano's "more than 20", TN D-3726's 19 to 35; and 23.155's
            // 25.5 lb over the 2.8 g to the limit, 9.1 lb/g, at least.
            assert!((20.0..35.0).contains(&per_g), "{per_g} lbf/g at {kt} KEAS");
        }
        // Both hands' full pull at the manoeuvring speed comes near the
        // limit load factor, 3.8, and does not go far past it; at the
        // never-exceed speed it does not either: the force a g holds.
        for (kt, least, most) in [(VA, 3.0, 4.2), (VNE, 3.2, 4.5)] {
            let t = steady(&ac, earth, kt);
            let (n, _) = measure::pull(&ac, earth, &t, 1.0, 3.0);
            println!("{kt} KEAS: full pull {n:.2} g");
            assert!((least..most).contains(&n), "{n} g with a full pull at {kt} KEAS");
        }
    });
}

#[test]
fn trimmed_it_takes_a_pull_to_fly_slower_and_a_push_to_fly_faster() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let speed = measure::true_airspeed(100.0 * KNOT, ALTITUDE, earth);
        let p = Problem::level(ALTITUDE, speed);
        let t = trim(&ac, earth, &p);
        assert!(t.converged);
        assert!(t.state.stick.x.abs() < 0.1, "trimmed with {} N of pull", t.state.stick.x);
        let slow = measure::force_off_trim(&ac, earth, &p, &t, 80.0 * KNOT).unwrap() / POUND_FORCE;
        let fast = measure::force_off_trim(&ac, earth, &p, &t, 125.0 * KNOT).unwrap() / POUND_FORCE;
        println!("80 KEAS: {slow:+.1} lbf, 125 KEAS: {fast:+.1} lbf");
        // The stable way, and clearly perceptible: several pounds.
        assert!(slow > 3.0 && fast < -3.0, "{slow} lbf at 80 KEAS, {fast} at 125");
        // Short of 23.173(a)'s 40 lb, beyond which the slope need not
        // hold: a light aircraft's speed stability is a matter of pounds.
        assert!(slow < 40.0 && fast > -40.0);
    });
}

#[test]
fn the_wheel_rolls_it_faster_until_the_ailerons_get_heavy_and_the_pedals_hold_less_slip() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let speeds = [60.0, 100.0, VNE];
        let flights: Vec<Trimmed> = speeds.iter().map(|&kt| steady(&ac, earth, kt)).collect();
        let rates: Vec<f64> = flights.iter().map(|t| measure::roll_rate(&ac, earth, t, 1.0)).collect();
        let slips: Vec<f64> = flights.iter().map(|t| measure::pedal_sideslip(&ac, earth, t, 1.0, 4.0)).collect();
        println!("roll rates {rates:.1?} deg/s, sideslips {slips:.1?} deg at {speeds:?} KEAS");
        // Slow, a full turn of the wheel is full aileron and the rate
        // goes with the speed; fast, 50 lb turns them less and less.
        assert!(rates[1] > 1.4 * rates[0], "{rates:?}");
        assert!(rates[2] < rates[1] * VNE / 100.0, "the ailerons got no heavier: {rates:?}");
        // A full pedal holds most slip slow, less fast.
        assert!(slips[0].abs() > slips[2].abs(), "{slips:?}");
        assert!(slips.iter().all(|s| (3.0..25.0).contains(&s.abs())), "{slips:?}");
    });
}

#[test]
fn a_held_force_trimmed_out_leaves_it_where_it_was() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let speed = measure::true_airspeed(100.0 * KNOT, ALTITUDE, earth);
        let t = trim(&ac, earth, &Problem::level(ALTITUDE, speed));
        assert!(t.converged);
        // Slowed to 80 KEAS with a pull, trimmed nose up at the trim
        // keys' rate (`input::TRIM_RATE`, 0.1 of the travel a second)
        // until it is gone, then let go.
        let (force, at, later) = measure::trim_out(&ac, earth, &t, 80.0 * KNOT, 0.1, 60.0, 20.0);
        println!("let go with {:.2} lbf held at {:.1} KEAS; {:.1} KEAS 20 s later", force / POUND_FORCE, at / KNOT, later / KNOT);
        assert!(force.abs() < 2.0 * POUND_FORCE, "{} lbf still held", force / POUND_FORCE);
        assert!((at / KNOT - 80.0).abs() < 2.0);
        // 23.173(b) asks no more than 10 % of a released aircraft; this
        // one holds its speed within a few knots.
        assert!((later - at).abs() < 3.0 * KNOT, "from {} to {} KEAS", at / KNOT, later / KNOT);
    });
}

#[test]
fn the_pilot_is_as_strong_as_part_23_asks() {
    let ac = aircraft();
    let pounds = |axis| ac.controls.strength(axis) / POUND_FORCE;
    assert_eq!([pounds(Axis::Pitch), pounds(Axis::Roll), pounds(Axis::Yaw)].map(f64::round), [75.0, 50.0, 150.0]);
}
