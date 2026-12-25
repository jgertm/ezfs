//! The SR22's weight and balance: the loading data in its flight model
//! file against the handbook's limits.

use sim::Aircraft;
use sim::loading::{Loads, balance, loads, overloads};

const POUND: f64 = 0.453_592_37;
const INCH: f64 = 0.0254;
const GALLON: f64 = 6.0 * POUND;

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/sr22/flight.json")
}

/// Front seats, rear seats, baggage (lb), fuel (gal).
fn stations(front: f64, rear: f64, baggage: f64, fuel_gal: f64) -> Loads {
    loads(&[front * POUND, rear * POUND, baggage * POUND, 0.5 * fuel_gal * GALLON, 0.5 * fuel_gal * GALLON])
}

#[test]
fn the_handbooks_moment_limits() {
    // Figure 6-8 (page 6-16) prints the least and the greatest moment for a
    // weight, in 1000 lb in, whole. The envelope of figure 2-4 gives them too.
    let ac = aircraft();
    let l = ac.description.loading.as_ref().expect("the SR22 has loading data");
    let names: Vec<&str> = l.stations.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Pilot and front passenger", "Rear passengers", "Baggage", "Left fuel", "Right fuel"]);
    let normal = &l.envelopes[0];
    for (pounds, least, most) in [(2700.0, 375.0, 400.0), (3050.0, 429.0, 452.0), (3400.0, 483.0, 504.0)] {
        for (moment, inside) in [(least - 1.5, false), (least + 1.5, true), (most - 1.5, true), (most + 1.5, false)] {
            let mut b = balance(l, ac.description.datum, &stations(340.0, 0.0, 0.0, 81.0));
            b.mass = pounds * POUND;
            b.arm = 1000.0 * moment / pounds * INCH;
            assert_eq!(normal.holds(&b), inside, "{pounds} lb with {moment}");
        }
    }
    // Four people of 170 lb with full tanks are over the weight.
    assert!(!normal.holds(&balance(l, ac.description.datum, &stations(340.0, 340.0, 0.0, 81.0))));
    assert!(normal.holds(&balance(l, ac.description.datum, &stations(340.0, 170.0, 60.0, 81.0))));
    assert!(overloads(l, &stations(340.0, 0.0, 130.0, 81.0)).is_empty());
    assert_eq!(overloads(l, &stations(340.0, 0.0, 140.0, 81.0)), ["Baggage"]);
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
