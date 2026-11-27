//! A flight carried across a reload of the page.
//!
//! The dev server reloads the page after a rebuild of its code, and the
//! page carries the flight across in the tab's session storage
//! (`app/src/reload.rs`): it saves the flight, reloads, and flies on from
//! where it was. Every reload of that tab saves it again, so a flight
//! that is never restarted can live through any number of builds.
//!
//! That is only right while the world it was started in is the world the
//! page now has. A flight standing at the start of a runway that the
//! build has since moved stands where the runway was: when Palo Alto's
//! runway came from the FAA's record instead of OurAirports, a tab that
//! had been open since went on starting 30 m off the new centreline, on
//! the grass, without the parking brake the new start sets. So a
//! snapshot names the airport it was flown at, the whole record of its
//! runways, and is restored only at that same airport.
//!
//! # The format
//!
//! JSON under the key `KEY`, an object of two members: `airport`, the
//! `airport::Airport` the page had, as its file has it; and `flight`, the
//! `flight::Flight`. The key has a version: a snapshot from before a
//! change to what the state means is not restored as if it were current.

use serde::{Deserialize, Serialize};

use crate::airport::Airport;
use crate::flight::Flight;

/// Where in session storage the snapshot is kept. v7: with its airport.
pub const KEY: &str = "flightsim.flight.v7";

#[derive(Serialize, Deserialize)]
struct Snapshot {
    airport: Airport,
    flight: Flight,
}

/// The snapshot of `flight`, flown at `airport`.
pub fn save(flight: &Flight, airport: &Airport) -> Option<String> {
    serde_json::to_string(&Snapshot { airport: airport.clone(), flight: *flight }).ok()
}

/// The flight in a snapshot, if it can be restored at `airport`: if the
/// snapshot still parses, and was flown at this same airport.
pub fn restore(json: &str, airport: &Airport) -> Option<Flight> {
    let snapshot: Snapshot = serde_json::from_str(json).ok()?;
    (snapshot.airport == *airport).then_some(snapshot.flight)
}
