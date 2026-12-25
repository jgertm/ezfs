//! The PC-21's weight and balance: the reference loading is the aircraft
//! as built, the acrobatic envelope is the data sheet's, and loadings
//! inside and outside it are told apart.

use sim::Aircraft;
use sim::loading::{Loading, balance, loads};

fn aircraft() -> Aircraft {
    flightlab::load("assets/aircraft/pc21/flight.json")
}

fn loading(ac: &Aircraft) -> &Loading {
    ac.description.loading.as_ref().expect("the PC-21 has loading data")
}

/// Front pilot, rear pilot (kg), fuel (litres), baggage (kg).
fn stations(front: f64, rear: f64, fuel_l: f64, baggage: f64) -> sim::loading::Loads {
    loads(&[front, rear, 0.5 * fuel_l * 0.806, 0.5 * fuel_l * 0.806, baggage])
}

/// Percent of the mean aerodynamic chord, from its derived leading edge
/// (airframe.toml, mac.position).
fn percent_mac(arm: f64) -> f64 {
    (arm * 1000.0 - 3950.0) / 17.85
}

#[test]
fn the_reference_loading_is_the_aircraft_as_built() {
    let ac = aircraft();
    let l = loading(&ac);
    let names: Vec<&str> = l.stations.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Front pilot", "Rear pilot", "Left fuel", "Right fuel", "Baggage"]);
    let loaded = ac.load(&loads(&l.reference)).unwrap();
    assert!((loaded.mass - 3100.0).abs() < 0.05);
    assert!(loaded.cg.length() < 1e-3, "{}", loaded.cg);
    let b = balance(l, ac.description.datum, &loads(&l.reference));
    assert!((percent_mac(b.arm) - 26.0).abs() < 0.05, "{} % MAC", percent_mac(b.arm));
    assert!(l.envelopes[0].holds(&b));
}

#[test]
fn the_envelope_is_the_data_sheets() {
    let ac = aircraft();
    let l = loading(&ac);
    let acrobatic = &l.envelopes[0];
    assert_eq!(acrobatic.name, "acrobatic");
    assert!((acrobatic.max_mass() - 3100.0).abs() < 1e-9);
    // FOCA F 56-35 page 3, clean: 24 to 28 % at 3100 kg, 19.5 to 24 % at
    // 2330 kg (gear down).
    let (forward, aft) = acrobatic.limits(3100.0);
    assert!((percent_mac(forward) - 24.0).abs() < 0.01 && (percent_mac(aft) - 28.0).abs() < 0.01);
    let (forward, aft) = acrobatic.limits(2330.0);
    assert!((percent_mac(forward) - 19.5).abs() < 0.01 && (percent_mac(aft) - 24.0).abs() < 0.01);

    // Solo from the front seat with full fuel is inside; two heavy crew,
    // full fuel and the baggage is over the weight.
    let datum = ac.description.datum;
    assert!(acrobatic.holds(&balance(l, datum, &stations(100.0, 0.0, 675.0, 0.0))));
    assert!(!acrobatic.holds(&balance(l, datum, &stations(130.0, 130.0, 675.0, 25.0))));
    // The baggage compartment takes 25 kg.
    assert_eq!(sim::loading::overloads(l, &stations(100.0, 0.0, 300.0, 30.0)), ["Baggage"]);
}
