//! The PC-21's controls under the pilot's force (`sim::controls`): a
//! manual elevator and rudder with servo tabs, ailerons with a hydraulic
//! booster (flight.toml, `[controls]`).
//!
//! **Sources.** Nothing of its control forces is published. What binds
//! them is what it was certified to (CS-23 with special conditions,
//! acrobatic, the data sheet's +8 g):
//!
//! - 14 CFR 23.143(c) (CS 23.143(c) the same): at most 60 lb of pull on
//!   a stick, 30 to the side, 150 on a pedal.
//! - 14 CFR 23.155(a): to reach the limit load factor, at least W/140,
//!   but need not be more than 35 lb, on a stick. So the stick force per
//!   g lies between 35 / 7 = 5.0 and 60 / 7 = 8.6 lb/g, if a pilot is
//!   to be able to reach +8 g at all.
//! - 14 CFR 23.173 and 23.175(b): trimmed in cruise, a pull to fly
//!   slower and a push to fly faster, "clearly perceptible", over 15 % of
//!   the speed or 40 knots either side; let go, the speed comes back
//!   within 10 % of the trim's. At the stick force per g a pilot can
//!   pull +8 g with, a fast aircraft's gradient is a fraction of a pound
//!   a knot (about 2 F/V, F the stick force per g): perceptible, light.
//! - Pilatus's 200 degrees a second at 250 KEAS with full aileron
//!   (brochure; held in performance_test.rs), and the data sheet's
//!   manoeuvring speed for the ailerons, Vmo, 370 KEAS: full aileron is
//!   allowed, and reached, to Vmo.

use flightlab::measure;
use flightlab::trim::{Problem, Trimmed, trim};
use flightlab::{Day, KNOT, fly};
use sim::controls::{Axis, POUND_FORCE};
use sim::{Aircraft, Controls, Earth};

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/pc21/flight.json")
}

/// Height the manoeuvres are flown at, m, over ground at sea level.
const ALTITUDE: f64 = 3000.0;

/// The stall speed clean, KCAS (factsheet), and the speed at which the
/// wing reaches +8 g, Vs sqrt(8); Vmo, KEAS (tcds:p2).
const VS: f64 = 92.0;
const VMO: f64 = 370.0;

/// Steady flight at an equivalent airspeed, kt: level if the engine can
/// hold it there, otherwise climbing or descending.
fn steady(ac: &Aircraft, earth: &Earth, kt: f64) -> Trimmed {
    trimmed(ac, earth, kt).1
}

/// The same, and the problem it solved.
fn trimmed(ac: &Aircraft, earth: &Earth, kt: f64) -> (Problem, Trimmed) {
    let speed = measure::true_airspeed(kt * KNOT, ALTITUDE, earth);
    let level = Problem::level(ALTITUDE, speed);
    let problems = [None, Some(1.0), Some(0.6), Some(0.3)].map(|throttle| match throttle {
        None => level,
        Some(x) => Problem::at_throttle(ALTITUDE, speed, x),
    });
    for p in problems {
        let t = trim(ac, earth, &p);
        if t.converged {
            return (p, t);
        }
    }
    panic!("no trim at {kt} KEAS");
}

#[test]
fn a_pilot_reaches_eight_g_with_between_35_and_60_pounds_at_any_speed() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let corner = VS * 8f64.sqrt();
        for kt in [250.0, VMO] {
            let t = steady(&ac, earth, kt);
            let per_g = measure::force_per_g(&ac, earth, &t, 0.05) / POUND_FORCE;
            let (n, _) = measure::pull(&ac, earth, &t, 1.0, 3.0);
            println!("{kt} KEAS: {per_g:.1} lbf/g, full pull {n:.2} g");
            assert!((5.0..8.6).contains(&per_g), "{per_g} lbf/g at {kt} KEAS");
            // Full force reaches the limit, as it must; and goes past it,
            // as a strong pull can: it is the force a g that bounds it,
            // with the overshoot of a sudden pull, not the elevator's
            // stops (which gave 15 g at 320 KEAS).
            let most = 1.0 + 1.3 * 60.0 / per_g;
            assert!(n > 8.0 && n < most, "{n} g with a full pull at {kt} KEAS, {most} the most");
        }
        let t = steady(&ac, earth, corner);
        let (n, _) = measure::pull(&ac, earth, &t, 1.0, 3.0);
        assert!(n > 7.0, "{n} g with a full pull at {corner} KEAS");
    });
}

#[test]
fn trimmed_it_takes_a_pull_to_fly_slower_and_a_push_to_fly_faster() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let (p, t) = trimmed(&ac, earth, 250.0);
        let slow = measure::force_off_trim(&ac, earth, &p, &t, 210.0 * KNOT).unwrap() / POUND_FORCE;
        let fast = measure::force_off_trim(&ac, earth, &p, &t, 290.0 * KNOT).unwrap() / POUND_FORCE;
        println!("210 KEAS: {slow:+.1} lbf, 290 KEAS: {fast:+.1} lbf");
        // The stable way, a pound or more 40 knots off.
        assert!(slow > 1.0 && fast < -1.0, "{slow} lbf at 210 KEAS, {fast} at 290");
    });
}

#[test]
fn the_booster_holds_full_aileron_to_vmo_and_the_pedals_hold_less_slip_fast() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let speeds = [150.0, 250.0, VMO];
        let flights: Vec<Trimmed> = speeds.iter().map(|&kt| steady(&ac, earth, kt)).collect();
        let rates: Vec<f64> = flights.iter().map(|t| measure::roll_rate(&ac, earth, t, 1.0)).collect();
        let slips: Vec<f64> = flights.iter().map(|t| measure::pedal_sideslip(&ac, earth, t, 1.0, 4.0)).collect();
        println!("roll rates {rates:.1?} deg/s, sideslips {slips:.1?} deg at {speeds:?} KEAS");
        assert!(rates[0] < rates[1] && rates[1] < rates[2], "{rates:?}");
        // At Vmo a full sideways force puts the ailerons on their stops.
        let fast = &flights[2];
        let c = Controls { roll: 1.0, ..measure::forces(&ac, fast) };
        let (end, _) = fly(&ac, earth, fast.state, 0.5, 25, |_, _| c);
        assert!(end.aileron > 0.98, "aileron at {} of its travel", end.aileron);
        assert!(end.stick.y / POUND_FORCE < 30.5);
        // The rudder is the pilot's: less slip the faster.
        assert!(slips[0].abs() > slips[1].abs() && slips[1].abs() > slips[2].abs(), "{slips:?}");
    });
}

#[test]
fn a_held_force_trimmed_out_leaves_it_where_it_was() {
    let ac = aircraft();
    Day::STANDARD.earth(|earth| {
        let t = steady(&ac, earth, 250.0);
        // Slowed to 200 KEAS with a pull, trimmed nose up at the trim
        // steady rate of 0.1 of the travel a second
        // until it is gone, then let go.
        let (force, at, later) = measure::trim_out(&ac, earth, &t, 200.0 * KNOT, 0.1, 60.0, 20.0);
        println!("let go with {:.2} lbf held at {:.1} KEAS; {:.1} KEAS 20 s later", force / POUND_FORCE, at / KNOT, later / KNOT);
        assert!(force.abs() < 2.0 * POUND_FORCE, "{} lbf still held", force / POUND_FORCE);
        assert!((at / KNOT - 200.0).abs() < 3.0);
        // 23.173(b): within 10 % of the speed it was trimmed to.
        assert!((later - at).abs() < 0.1 * at, "from {} to {} KEAS", at / KNOT, later / KNOT);
    });
}

#[test]
fn the_pilot_is_as_strong_as_part_23_asks() {
    let ac = aircraft();
    let pounds = |axis| ac.controls.strength(axis) / POUND_FORCE;
    assert_eq!([pounds(Axis::Pitch), pounds(Axis::Roll), pounds(Axis::Yaw)].map(f64::round), [60.0, 30.0, 150.0]);
}

/// The aircraft at `kg` with its centre of gravity at `percent` of the
/// mean aerodynamic chord: FS 3950 + 17.85 mm a percent (airframe.toml
/// `[mac]`), the reference loading being at FS 4414.
fn at_mac(ac: &Aircraft, kg: f64, percent: f64) -> Aircraft {
    let station = 3950.0 + 17.85 * percent;
    ac.loaded(kg, (4414.0 - station) / 1000.0)
}

#[test]
fn the_force_a_g_holds_at_the_limits_of_the_centre_of_gravity() {
    // The data sheet's acrobatic range, clean (tcds:p3): 24 to 28 % at
    // 3100 kg, 28 % aft from 2450 kg. Forward the stick is heaviest, aft
    // lightest: 23.143 and 23.155 bind there, not at the middle.
    Day::STANDARD.earth(|earth| {
        for (kg, percent) in [(3100.0, 24.0), (3100.0, 28.0), (2450.0, 28.0)] {
            let ac = at_mac(&aircraft(), kg, percent);
            let t = steady(&ac, earth, 250.0);
            let per_g = measure::force_per_g(&ac, earth, &t, 0.05) / POUND_FORCE;
            println!("{kg} kg at {percent} %: {per_g:.1} lbf/g");
            assert!((5.0..8.6).contains(&per_g), "{per_g} lbf/g at {kg} kg, {percent} %");
        }
    });
}

/// One step of the cockpit's pitch trim (`input::trim::STEP`, at the
/// rate the trim has at that speed) moves the steady vertical speed, the
/// throttle held, by less than the 50 fpm a pilot holds level to: at the
/// cruise Pilatus gives, 335 KTAS (performance.toml, web), at 10,000 ft,
/// where the aircraft is fastest in level flight (337 KTAS, factsheet).
#[test]
fn one_step_of_pitch_trim_moves_a_cruise_by_less_than_50_fpm() {
    let ac = aircraft();
    let altitude = 10_000.0 * flightlab::FOOT;
    Day::STANDARD.earth(|earth| {
        let p = Problem::level(altitude, 335.0 * KNOT);
        let t = trim(&ac, earth, &p);
        assert!(t.converged);
        let rate = ac.controls.pitch.trim_rate(sim::aero::air_at(&ac, earth, &t.state, &sim::geodesy::local(t.state.pos)).qbar);
        let (climb, speed) = measure::per_trim_step(&ac, earth, &p, &t, input::trim::STEP * rate);
        let fpm = climb / flightlab::FEET_PER_MINUTE;
        println!("one step: {fpm:+.1} fpm, {:+.2} kt", speed / KNOT);
        assert!(fpm.abs() < 50.0, "{fpm} fpm");
    });
}
