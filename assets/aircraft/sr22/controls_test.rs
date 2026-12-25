//! The SR22's controls under the pilot's force (`sim::controls`).
//!
//! No measurement of an SR22's control forces was found. The checks are
//! those of the 172S (`c172sp/controls_test.rs`), which give their sources:
//! 14 CFR part 23 (amendment 23-50) and MIL-F-8785B Class II-L, with at most
//! 43 lb a g for a wheel and a limit of 3.8 g, which NASA TN D-3726 found
//! right for this class.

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
fn the_pull_for_a_g() {
    Day::STANDARD.earth(|earth| light::the_pull_for_a_g(&aircraft(), earth, &SR22, 43.0));
}

#[test]
fn trimmed_it_takes_a_pull_to_fly_slower_and_a_push_to_fly_faster() {
    Day::STANDARD.earth(|earth| light::trimmed_it_takes_a_pull_to_fly_slower_and_a_push_to_fly_faster(&aircraft(), earth, 130.0));
}

#[test]
fn a_held_force_trimmed_out_leaves_it_where_it_was() {
    Day::STANDARD.earth(|earth| light::a_held_force_trimmed_out_leaves_it_where_it_was(&aircraft(), earth, 130.0));
}

#[test]
fn it_rolls_faster_with_speed_and_slips_less() {
    Day::STANDARD.earth(|earth| light::it_rolls_faster_with_speed_and_slips_less(&aircraft(), earth, &SR22));
}

#[test]
fn the_force_a_g_holds_at_the_limits_of_the_centre_of_gravity() {
    // The normal category's range (poh:2-9), from the reference at FS 145.2.
    let ahead = |station: f64| (145.2 - station) * 0.0254;
    let limits = [(3400.0, ahead(142.3), ahead(148.1)), (2700.0, ahead(139.1), ahead(148.1))];
    Day::STANDARD.earth(|earth| light::the_force_a_g_holds_at_the_limits_of_the_centre_of_gravity(&aircraft(), earth, &SR22, &limits));
}

#[test]
fn one_step_of_pitch_trim_moves_a_cruise_by_less_than_50_fpm() {
    Day::STANDARD.earth(|earth| light::one_step_of_pitch_trim_moves_a_cruise_by_less_than_50_fpm(&aircraft(), earth, &SR22, input::trim::STEP));
}
