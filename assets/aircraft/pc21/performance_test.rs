//! The PC-21 flown against its published figures: every check of `handbook.rs`
//! must come out within its tolerance.

#[path = "handbook.rs"]
mod handbook;

use flightlab::fitting::{outcomes, table};
use flightlab::reference::Reference;

#[test]
fn performs_as_the_handbook_says() {
    let ac = flightlab::load("assets/aircraft/pc21/flight.json");
    let reference = Reference::load("assets/aircraft/pc21/reference");
    let checks = handbook::checks(&reference);
    let all = outcomes(&ac, &checks, true, |_| true);
    println!("{}", table(&all));
    let out: Vec<_> = all.iter().filter(|o| !o.passes()).collect();
    assert!(out.is_empty(), "{} of {} checks are outside tolerance:\n{}", out.len(), all.len(), table(&out.into_iter().cloned().collect::<Vec<_>>()));
}
