//! Holds the flown performance to the published figures.

use sim as _;

#[path = "handbook.rs"]
mod handbook;

use flightlab::fitting::{outcomes, table};
use flightlab::reference::Reference;

#[test]
fn performance_against_the_published_figures() {
    let ac = flightlab::load("assets/aircraft/crj7/flight.json");
    let reference = Reference::load("assets/aircraft/crj7/reference");
    let all = outcomes(&ac, &handbook::checks(&reference), true, |_| true);
    println!("{}", table(&all));
    let missed: Vec<_> = all.iter().filter(|x| !x.passes()).map(|x| x.name.clone()).collect();
    assert!(missed.is_empty(), "outside tolerance: {missed:?}");
}
