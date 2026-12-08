//! The airports drawn from their records alone (airports.bzl), against
//! the index of airports flights start at (`airfield::index`), which is
//! made from the same record by another tool (`//gazetteer`): every
//! runway each draws has its ends where the index has them and its
//! width, and the list is every airport of the index in the Bay Area's
//! terrain, surveyed or not.

use std::fs;

use airfield::index::Index;

/// WGS 84's semi-major axis, m, and first eccentricity squared (NIMA
/// TR8350.2, tables 3.1 and 3.3).
const A: f64 = 6_378_137.0;
const E2: f64 = 6.694_379_990_14e-3;

/// The `bay_area` terrain set's root tiles: level 8, x 81 to 83, y 180
/// to 182 (assets/terrain/BUILD.bazel).
fn in_bay_area(lat: f64, lon: f64) -> bool {
    let size = 180.0 / 256.0;
    let (x, y) = (((lon + 180.0) / size).floor(), ((lat + 90.0) / size).floor());
    (81.0..=83.0).contains(&x) && (180.0..=182.0).contains(&y)
}

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The distance between two points, m, on the plane touching the
/// ellipsoid at the first.
fn apart(from: (f64, f64), to: (f64, f64)) -> f64 {
    let phi = from.0.to_radians();
    let w = (1.0 - E2 * phi.sin().powi(2)).sqrt();
    let (n, e) = ((to.0 - from.0).to_radians() * A * (1.0 - E2) / w.powi(3), (to.1 - from.1).to_radians() * A / w * phi.cos());
    n.hypot(e)
}

fn names(variable: &str) -> Vec<String> {
    std::env::var(variable).unwrap_or_else(|_| panic!("{variable} is set by the build")).split(',').map(str::to_string).collect()
}

#[test]
fn every_record_only_runway_is_where_the_index_has_it() {
    let index = Index::from_json(&read("assets/airports/airports.json")).unwrap();
    let record_only = names("RECORD_ONLY");
    assert!(record_only.len() >= 20, "{record_only:?}");
    for name in &record_only {
        let drawn = airfield::airport::Airport::from_json(&read(&format!("assets/airports/{name}.runways.json"))).unwrap();
        let code = name.to_uppercase();
        let indexed = index.entry(&code).unwrap_or_else(|| panic!("{code} is not in the index"));
        // Every runway of the index is drawn, its ends in the same order.
        assert_eq!(drawn.runways.len(), indexed.runways.len(), "{code}");
        for (d, i) in drawn.runways.iter().zip(&indexed.runways) {
            assert!((d.width - i.width).abs() < 0.01, "{code}: {} m wide, the index {} m", d.width, i.width);
            for (d, i) in d.ends.iter().zip(&i.ends) {
                assert_eq!(d.id, i.id, "{code}");
                let off = apart((i.lat, i.lon), (d.lat, d.lon));
                assert!(off < 0.01, "{code} {}: {off:.3} m from the index's", d.id);
                assert!((d.displaced - i.displaced).abs() < 0.01, "{code} {}", d.id);
            }
        }
    }
}

#[test]
fn every_airport_of_the_index_in_the_bay_area_is_drawn() {
    let index = Index::from_json(&read("assets/airports/airports.json")).unwrap();
    let mut listed = names("AIRPORTS");
    listed.sort();
    let mut there: Vec<String> = index
        .airports
        .iter()
        .filter(|e| e.runways.iter().flat_map(|r| &r.ends).all(|end| in_bay_area(end.lat, end.lon)))
        .map(|e| e.icao.to_lowercase())
        .collect();
    there.sort();
    assert_eq!(listed, there, "airports.bzl against the index's airports in the bay_area terrain");
}
