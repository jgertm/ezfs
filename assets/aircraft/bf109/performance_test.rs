//! Holds the flown performance to the published figures.

#[path = "handbook.rs"]
mod handbook;

use flightlab::fitting::{outcomes, table};
use flightlab::reference::Reference;

#[test]
fn flown_performance_against_the_handbook() {
    let ac = flightlab::load("assets/aircraft/bf109/flight.json");
    let reference = Reference::load("assets/aircraft/bf109/reference");
    let checks = handbook::checks(&reference);
    let all = outcomes(&ac, &checks, true, |_| true);
    println!("{}", table(&all));
    for result in all {
        assert!(result.passes(), "{} outside tolerance", result.name);
    }
}
