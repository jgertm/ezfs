//! The 172S's controls under the pilot's force (`sim::controls`): what
//! a pull, a turn of the wheel and a push on a pedal do at each speed.
//!
//! **Sources.** No measurement of a 172's control forces was found.
//! What there is:
//!
//! - E. Kolano, "Flight control forces", AOPA Flight Training, March
//!   1999: the 172's "stick force per G is more than 20 lb/G", and about
//!   40 lb at three g: a teacher's round figures, not a measurement.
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
//! The elevator's hinge moments are published (flight.toml); the wheel's
//! travel is the 13 in owners measure, not a document's, so these check
//! both against the figures above.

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
fn a_pull_of_fifteen_pounds_a_g_and_the_limit_load_within_two_hands() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let mut gradients = Vec::new();
        for kt in [VA, 120.0] {
            let t = steady(&ac, earth, kt);
            let per_g = measure::force_per_g(&ac, earth, &t, 0.1) / POUND_FORCE;
            println!("{kt} KEAS: {per_g:.1} lbf/g");
            // 23.155(a): at least 25.5 lb over the 2.8 g to the limit,
            // 9.1 lb/g; MIL-F-8785B Class II-L for a wheel and a limit of
            // 3.8 g, at most 43 lb/g, which TN D-3726 found right for this
            // class. FINDING: 15 to 17 lb/g, under its 16 at the least
            // fast and under the 19 to 35 it measured on its aircraft and
            // Kolano's 20 for the 172. The force side is published (the
            // hinge moments) or measured by owners (the travel); the
            // elevator is half again as strong as published
            // (handling_test.rs), so a g takes less of it, and less force.
            assert!((9.1..43.0).contains(&per_g), "{per_g} lbf/g at {kt} KEAS");
            gradients.push(per_g);
        }
        // Both hands' full pull at the manoeuvring speed reaches the
        // limit load factor, 3.8, where the wing stalls; at the
        // never-exceed speed it goes past it by as much as the force a g
        // allows, with the overshoot of a sudden pull, and no more.
        for (kt, per_g) in [(VA, gradients[0]), (VNE, gradients[1])] {
            let t = steady(&ac, earth, kt);
            let (n, _) = measure::pull(&ac, earth, &t, 1.0, 3.0);
            let most = 1.0 + 1.3 * 75.0 / per_g;
            println!("{kt} KEAS: full pull {n:.2} g, {most:.2} g the most");
            assert!(n > 3.4 && n < most, "{n} g with a full pull at {kt} KEAS");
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
fn full_aileron_to_vne_and_the_pedals_hold_less_slip_fast() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let speeds = [60.0, 100.0, VNE];
        let flights: Vec<Trimmed> = speeds.iter().map(|&kt| steady(&ac, earth, kt)).collect();
        let rates: Vec<f64> = flights.iter().map(|t| measure::roll_rate(&ac, earth, t, 1.0)).collect();
        let slips: Vec<f64> = flights.iter().map(|t| measure::pedal_sideslip(&ac, earth, t, 1.0, 4.0)).collect();
        println!("roll rates {rates:.1?} deg/s, sideslips {slips:.1?} deg at {speeds:?} KEAS");
        // The Frise ailerons' hinge moments are small (Ch_delta -0.1):
        // 50 lb turns them to their stops at any speed to Vne, and the
        // roll rate goes with the speed, p b / 2V the same.
        assert!(rates[1] > 1.4 * rates[0], "{rates:?}");
        let (low, high) = (rates[1] / 100.0, rates[2] / VNE);
        assert!((high / low - 1.0).abs() < 0.1, "p b / 2V {low} at 100 KEAS, {high} at Vne");
        let fast = &flights[2];
        let c = sim::Controls { roll: 1.0, ..measure::forces(&ac, fast) };
        let (end, _) = flightlab::fly(&ac, earth, fast.state, 0.5, 25, |_, _| c);
        assert!(end.aileron > 0.98, "aileron at {} of its travel at Vne", end.aileron);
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
        // steady rate of 0.1 of the travel a second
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

/// The aircraft at `pounds` with its centre of gravity at FS `station`
/// (in), the reference loading being at FS 44.0.
fn at_station(ac: &Aircraft, pounds: f64, station: f64) -> Aircraft {
    ac.loaded(pounds * flightlab::POUND, (44.0 - station) * 0.0254)
}

#[test]
fn the_force_a_g_holds_at_the_limits_of_the_centre_of_gravity() {
    // The normal category's range (tcds:p20): FS 41.0 to 47.3 at 2550 lb,
    // 35.0 to 47.3 at 1950. 23.155's least force binds aft and light;
    // forward and heavy, the most force.
    Day::STANDARD.earth(|earth| {
        let mut gradients = Vec::new();
        for (pounds, station) in [(2550.0, 41.0), (2550.0, 47.3), (1950.0, 35.0), (1950.0, 47.3)] {
            let ac = at_station(&aircraft(), pounds, station);
            let t = steady(&ac, earth, VA);
            let per_g = measure::force_per_g(&ac, earth, &t, 0.1) / POUND_FORCE;
            println!("{pounds} lb at FS {station}: {per_g:.1} lbf/g");
            gradients.push(per_g);
        }
        // 23.155(a): 25.5 lb over the 2.8 g to the limit at least, at any
        // loading; and the forward end heavier than the aft.
        assert!(gradients.iter().all(|&g| g > 9.1), "{gradients:?}");
        assert!(gradients[0] > gradients[1] && gradients[2] > gradients[3], "{gradients:?}");
    });
}

/// One step of the cockpit's pitch trim (`input::trim::STEP`) moves the
/// steady vertical speed at cruise, the throttle held, by less than the
/// 50 fpm a pilot holds level to: at the handbook's fastest cruise at
/// standard temperature, 118 KTAS at 2000 ft and 2550 rpm (figure 5-8).
#[test]
fn one_step_of_pitch_trim_moves_a_cruise_by_less_than_50_fpm() {
    let ac = aircraft();
    let altitude = 2000.0 * flightlab::FOOT;
    Day::STANDARD.earth(|earth| {
        let p = Problem::level(altitude, 118.0 * KNOT);
        let t = trim(&ac, earth, &p);
        assert!(t.converged);
        let (climb, speed) = measure::per_trim_step(&ac, earth, &p, &t, input::trim::STEP);
        let fpm = climb / flightlab::FEET_PER_MINUTE;
        println!("one step: {fpm:+.1} fpm, {:+.2} kt", speed / KNOT);
        assert!(fpm.abs() < 50.0, "{fpm} fpm");
    });
}
