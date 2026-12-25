//! How the Archer III handles: what its handbook does not give.
//!
//! No measurement of an Archer's derivatives was found. The nearest is
//! V. Klein, "Determination of stability and control parameters of a light
//! airplane from flight data using two estimation methods", NASA TP-1306,
//! 1979 (NTRS 19790011900): another low-wing single of four seats with a
//! stabilator. Its proportions are the Archer's: aspect ratio 7.35 against
//! 7.41, a stabilator of 0.185 of the wing's area against 0.185, on an arm
//! of 3.1 chords against 2.9. The model is flown at that airplane's centre
//! of gravity, 20.6 % of the mean chord, and lift coefficient. The
//! derivatives are the maximum likelihood ones: longitudinal, the mean of
//! the two runs of table XI, whose Cm_q holds the lag of the downwash too;
//! lateral, table XIII at a lift coefficient of 0.62.
//!
//! The manoeuvres are those of any light single (`flightlab::light`).

use flightlab::light::{self, Light};
use flightlab::measure;
use flightlab::{Day, POUND};
use sim::Aircraft;

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/pa28/flight.json")
}

/// The speeds of `reference/speeds.toml`, calibrated.
const ARCHER: Light =
    Light { climb: 77.8, cruise: 110.0, approach: 68.0, manoeuvring: 111.0, never_exceed: 148.0, limit: 3.8, weight: 2550.0 };

/// The aircraft at `pounds` with its centre of gravity `fraction` of the
/// way along the mean aerodynamic chord: 58.6 in from FS 80.3 (the planform
/// of airframe.toml `[wing]`), the reference loading being at FS 90.8.
fn at_mac(ac: &Aircraft, pounds: f64, fraction: f64) -> Aircraft {
    ac.loaded(pounds * POUND, (90.8 - (80.3 + fraction * 58.6)) * 0.0254)
}

#[test]
fn derivatives_are_those_flown_with_a_like_airplane() {
    let ac = at_mac(&aircraft(), 2400.0, 0.206);
    Day::STANDARD.earth(|earth| {
        let (p, t) = light::level(&ac, earth, 86.0);
        let d = measure::derivatives(&ac, earth, &p, &t);
        println!("{d:#?}");
        assert!((d.lift / 0.62 - 1.0).abs() < 0.1, "flown at CL {} against 0.62", d.lift);
        // The simulation delays the wing's wake on its way to the tail, which
        // steady derivatives do not show. In flight it adds to the damping
        // the tail's moment times the slope of the downwash, 2 CL_alpha /
        // (pi A), over the arm of 2.9 chords.
        let lag = d.pitch_elevator * 2.0 * d.lift_alpha / (std::f64::consts::PI * 7.41) * 2.0 * 2.9;
        light::compare(&[
            ("CL_alpha", d.lift_alpha, 5.45, 0.3),
            ("Cm_alpha", d.pitch_alpha, -0.865, 0.3),
            ("Cm_elevator", d.pitch_elevator, -3.16, 0.3),
            ("Cm_q", d.pitch_q + lag, -24.4, 0.3),
            ("CY_beta", d.side_beta, -0.662, 0.3),
            // FINDING: the model rolls out of a sideslip harder than that
            // airplane, whose dihedral the report does not give
            // (README, "Performance and handling").
            ("Cl_beta", d.roll_beta, -0.079, 0.75),
            ("Cl_p", d.roll_p, -0.55, 0.3),
            ("Cl_r", d.roll_r, 0.13, 0.3),
            ("Cl_aileron", d.roll_aileron, 0.238, 0.3),
            ("Cn_beta", d.yaw_beta, 0.077, 0.3),
            // FINDING: half as much damping in yaw. The model's is what its fin
            // gives on its arm: 2 l / b times its part of Cn_beta.
            ("Cn_r", d.yaw_r, -0.139, 0.5),
            ("Cn_rudder", d.yaw_rudder, -0.072, 0.3),
        ]);
    });
}

/// The stabilator's angle in level flight, against the lift coefficient, at
/// two centres of gravity: figure 14 of the same report, to 0.2 degrees.
/// It is what is left to the stops, 14 degrees up and 2 down.
#[test]
fn the_stabilator_trims_where_that_of_a_like_airplane_does() {
    Day::STANDARD.earth(|earth| {
        for (fraction, line) in [(0.145, [(0.5, -3.1), (0.8, -4.4)]), (0.266, [(0.5, -1.8), (0.8, -2.5)])] {
            let ac = at_mac(&aircraft(), 2400.0, fraction);
            for (lift, flown) in line {
                let area = 170.0 * 0.3048 * 0.3048;
                let eas = (2.0 * 2400.0 * POUND * sim::atmosphere::G0 / (1.225 * area * lift)).sqrt();
                let (_, t) = light::level(&ac, earth, measure::true_airspeed(eas, light::ALTITUDE, earth) / flightlab::KNOT);
                let angle = t.state.elevator.to_degrees();
                println!("at {fraction} of the chord, CL {lift}: {angle:.2} degrees against {flown}");
                assert!((angle - flown).abs() < 2.0, "at {fraction} of the chord, CL {lift}: {angle} degrees against {flown}");
            }
        }
    });
}

#[test]
fn the_short_period_is_nearly_dead_beat() {
    Day::STANDARD.earth(|earth| light::the_short_period_is_nearly_dead_beat(&aircraft(), earth, &ARCHER));
}

#[test]
fn the_phugoid_is_lanchesters() {
    Day::STANDARD.earth(|earth| light::the_phugoid_is_lanchesters(&aircraft(), earth, &ARCHER));
}

#[test]
fn the_dutch_roll_is_quick_and_damped() {
    Day::STANDARD.earth(|earth| light::the_dutch_roll_is_quick_and_damped(&aircraft(), earth, &ARCHER));
}

#[test]
fn it_rolls_briskly_with_adverse_yaw_and_spirals_slowly() {
    // The ailerons go 25 degrees up and 12.5 down.
    let travel = 18.75f64.to_radians();
    Day::STANDARD.earth(|earth| light::it_rolls_briskly_with_adverse_yaw_and_spirals_slowly(&aircraft(), earth, &ARCHER, travel, 0.07));
}

#[test]
fn it_trims_hands_off_in_climb_cruise_and_approach() {
    Day::STANDARD.earth(|earth| light::it_trims_hands_off_in_climb_cruise_and_approach(&aircraft(), earth, &ARCHER));
}

#[test]
fn a_power_off_stall_breaks_and_recovers_with_the_stick_forward() {
    // The handbook, 4.7: conventional; the loss of altitude is 100 to 350 ft.
    Day::STANDARD.earth(|earth| light::a_power_off_stall_breaks_and_recovers(&aircraft(), earth, &ARCHER, 350.0));
}
