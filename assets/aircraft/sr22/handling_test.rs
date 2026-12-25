//! How the SR22 handles: what its handbook does not give.
//!
//! No measurement of an SR22's derivatives was found. The manoeuvres are
//! those of any light single (`flightlab::light`), which gives their
//! references.

use flightlab::Day;
use flightlab::light::{self, Light};
use sim::Aircraft;

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/sr22/flight.json")
}

/// The speeds of `reference/speeds.toml`, calibrated.
const SR22: Light =
    Light { climb: 101.0, cruise: 160.0, approach: 80.0, manoeuvring: 135.0, never_exceed: 204.0, limit: 3.8, weight: 3400.0 };

#[test]
fn the_short_period_is_nearly_dead_beat() {
    Day::STANDARD.earth(|earth| light::the_short_period_is_nearly_dead_beat(&aircraft(), earth, &SR22));
}

#[test]
fn the_phugoid_is_lanchesters() {
    Day::STANDARD.earth(|earth| light::the_phugoid_is_lanchesters(&aircraft(), earth, &SR22));
}

#[test]
fn the_dutch_roll_is_quick_and_damped() {
    Day::STANDARD.earth(|earth| light::the_dutch_roll_is_quick_and_damped(&aircraft(), earth, &SR22));
}

#[test]
fn it_rolls_briskly_with_adverse_yaw_and_spirals_slowly() {
    // FINDING: 0.055, below the textbook's 0.07. The ailerons go 12.5 degrees
    // (tcds:II), two thirds of the Archer's, and take a quarter of the span (poh:6-5).
    let travel = 12.5f64.to_radians();
    Day::STANDARD.earth(|earth| light::it_rolls_briskly_with_adverse_yaw_and_spirals_slowly(&aircraft(), earth, &SR22, travel, 0.05));
}

#[test]
fn it_reverses_a_bank_on_the_approach_in_4_seconds() {
    Day::STANDARD.earth(|earth| light::it_reverses_a_bank_on_the_approach_in_4_seconds(&aircraft(), earth, &SR22));
}

#[test]
fn it_trims_hands_off_in_climb_cruise_and_approach() {
    Day::STANDARD.earth(|earth| light::it_trims_hands_off_in_climb_cruise_and_approach(&aircraft(), earth, &SR22));
}

#[test]
fn a_power_off_stall_breaks_and_recovers_with_the_stick_forward() {
    // The handbook, 4-19: conventional; the altitude loss of a gentle stall is not given. The Archer's limit is taken.
    Day::STANDARD.earth(|earth| light::a_power_off_stall_breaks_and_recovers(&aircraft(), earth, &SR22, 350.0));
}
