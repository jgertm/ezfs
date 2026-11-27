//! A flight carried across a reload of the page (`session::snapshot`):
//! restored at the airport it was flown at, and at no other, so that a
//! flight standing where a runway used to be is not carried onto a build
//! that has moved the runway.

use session::airport::{Airport, End, Runway};
use session::flight::Flight;
use session::snapshot::{restore, save};
use sim::{Aircraft, Earth};

fn aircraft() -> Aircraft {
    let path = "assets/aircraft/c172sp/flight.json";
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    Aircraft::from_json(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Palo Alto as the build has it, from the FAA's record.
fn faa() -> Airport {
    let path = "assets/airports/kpao.runways.json";
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    Airport::from_json(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Palo Alto as the page had it before, from OurAirports: the end of 31
/// some 40 m east of the FAA's.
fn ourairports() -> Airport {
    let end = |id: &str, lat, lon| End { id: id.into(), lat, lon, displaced: 0.0 };
    Airport {
        runways: vec![Runway {
            width: 21.0,
            ends: [end("13", 37.463_798_52, -122.117_996_2), end("31", 37.458_499_91, -122.111_999_5)],
        }],
        ..faa()
    }
}

fn started_at(airport: &Airport) -> Flight {
    Flight::on_runway(&aircraft(), &Earth::SMOOTH, &airport.site("31").expect("runway 31"))
}

#[test]
fn a_flight_is_carried_across_a_reload_at_the_same_airport() {
    let flight = started_at(&faa());
    let restored = restore(&save(&flight, &faa()).expect("saved"), &faa()).expect("restored");
    assert_eq!(restored.state.pos, flight.state.pos);
    assert!(restored.parking_brake);
}

#[test]
fn a_flight_started_at_a_runway_since_moved_is_not() {
    let old = started_at(&ourairports());
    let new = started_at(&faa());
    // The two starts are as far apart as the user's screenshot showed.
    let apart = (old.state.pos - new.state.pos).length();
    assert!((30.0..50.0).contains(&apart), "{apart} m apart");
    assert!(restore(&save(&old, &ourairports()).expect("saved"), &faa()).is_none());
}

#[test]
fn a_snapshot_without_its_airport_is_not() {
    let bare = serde_json::to_string(&started_at(&faa())).expect("a flight");
    assert!(restore(&bare, &faa()).is_none());
}
