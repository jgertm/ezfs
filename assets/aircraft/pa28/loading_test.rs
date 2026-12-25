//! The Archer III's weight and balance: the loading data in its flight
//! model file against the handbook's worked example.

use sim::Aircraft;
use sim::loading::{Loads, balance, loads, overloads};

const POUND: f64 = 0.453_592_37;
const INCH: f64 = 0.0254;
const GALLON: f64 = 6.0 * POUND;

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/pa28/flight.json")
}

/// Front seats, rear seats, baggage (lb), fuel (gal).
fn stations(front: f64, rear: f64, baggage: f64, fuel_gal: f64) -> Loads {
    loads(&[front * POUND, rear * POUND, baggage * POUND, 0.5 * fuel_gal * GALLON, 0.5 * fuel_gal * GALLON])
}

#[test]
fn the_handbook_sample_loading_problem() {
    // Figure 6-9 (page 6-9): 1590 lb empty (moment 139125 lb in), 340 lb in
    // the front seats and 340 in the rear, 48 gal of fuel: 2558 lb and
    // 234009 lb in on the ramp, 2550 lb and 233249 at take-off.
    let ac = aircraft();
    let l = ac.description.loading.as_ref().expect("the Archer III has loading data");
    let names: Vec<&str> = l.stations.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Pilot and front passenger", "Rear passengers", "Baggage", "Left fuel", "Right fuel"]);
    let datum = ac.description.datum;
    let (normal, utility) = (&l.envelopes[0], &l.envelopes[1]);
    assert_eq!((normal.name.as_str(), utility.name.as_str()), ("normal", "utility"));
    for (fuel, pounds, moment) in [(48.0, 2558.0, 234_009.0), (48.0 - 8.0 / 6.0, 2550.0, 233_249.0)] {
        let b = balance(l, datum, &stations(340.0, 340.0, 0.0, fuel));
        assert!((b.mass / POUND - pounds).abs() < 1e-6, "{} lb", b.mass / POUND);
        let found = b.mass / POUND * b.arm / INCH;
        assert!((found - moment).abs() < 20.0, "{found} lb in against {moment}");
        assert!(b.centre.y.abs() < 1e-12, "off the centreline by {} m", b.centre.y);
        // The ramp weight is over what a take-off allows.
        assert_eq!(normal.holds(&b), pounds == 2550.0);
        assert!(!utility.holds(&b));
    }
    assert!(overloads(l, &stations(340.0, 0.0, 200.0, 48.0)).is_empty());
    assert_eq!(overloads(l, &stations(340.0, 0.0, 210.0, 48.0)), ["Baggage"]);
}

#[test]
fn the_reference_loading_is_the_aircraft_as_built() {
    let ac = aircraft();
    let reference = loads(&ac.description.loading.as_ref().unwrap().reference);
    let loaded = ac.load(&reference).unwrap();
    assert!((loaded.mass - ac.mass).abs() < 0.05);
    assert!(loaded.cg.length() < 1e-3, "{}", loaded.cg);
    assert!(loaded.inertia.abs_diff_eq(ac.inertia, 1e-6), "{} against {}", loaded.inertia, ac.inertia);
}
