//! The Archer III's controls under the pilot's force (`sim::controls`).
//!
//! No measurement of an Archer's control forces was found. The checks are
//! those of the 172S (`c172sp/controls_test.rs`), which give their sources:
//! 14 CFR part 23 (amendment 23-50) and MIL-F-8785B Class II-L, with at most
//! 43 lb a g for a wheel and a limit of 3.8 g, which NASA TN D-3726 found
//! right for this class.

use flightlab::Day;
use flightlab::light::{self, Light};
use sim::Aircraft;

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/pa28/flight.json")
}

/// The speeds of `reference/speeds.toml`, calibrated.
const ARCHER: Light =
    Light { climb: 77.8, cruise: 110.0, approach: 68.0, manoeuvring: 111.0, never_exceed: 148.0, limit: 3.8, weight: 2550.0 };

#[test]
fn the_pull_for_a_g() {
    Day::STANDARD.earth(|earth| light::the_pull_for_a_g(&aircraft(), earth, &ARCHER, 43.0));
}

#[test]
fn trimmed_it_takes_a_pull_to_fly_slower_and_a_push_to_fly_faster() {
    Day::STANDARD.earth(|earth| light::trimmed_it_takes_a_pull_to_fly_slower_and_a_push_to_fly_faster(&aircraft(), earth, 100.0));
}

#[test]
fn a_held_force_trimmed_out_leaves_it_where_it_was() {
    Day::STANDARD.earth(|earth| light::a_held_force_trimmed_out_leaves_it_where_it_was(&aircraft(), earth, 100.0));
}

#[test]
fn it_rolls_faster_with_speed_and_slips_less() {
    Day::STANDARD.earth(|earth| light::it_rolls_faster_with_speed_and_slips_less(&aircraft(), earth, &ARCHER));
}

#[test]
fn the_force_a_g_holds_at_the_limits_of_the_centre_of_gravity() {
    // The normal category's range (poh:2-5), from the reference at FS 90.8.
    let ahead = |station: f64| (90.8 - station) * 0.0254;
    let limits = [(2550.0, ahead(88.6), ahead(93.0)), (2050.0, ahead(82.0), ahead(93.0))];
    Day::STANDARD.earth(|earth| light::the_force_a_g_holds_at_the_limits_of_the_centre_of_gravity(&aircraft(), earth, &ARCHER, &limits));
}

#[test]
fn one_step_of_pitch_trim_moves_a_cruise_by_less_than_50_fpm() {
    Day::STANDARD.earth(|earth| light::one_step_of_pitch_trim_moves_a_cruise_by_less_than_50_fpm(&aircraft(), earth, &ARCHER, input::trim::STEP));
}
