//! The index of airports flights can start at (`airfield::index`), as
//! built from the FAA's airport data, against the real world.
//!
//! The independent source is OpenStreetMap: its runways are drawn by
//! its mappers over aerial imagery, not taken from the FAA, each a way
//! tagged `aeroway=runway` from one end of the pavement to the other,
//! with the runway's designators as its `ref` ("10L/28R"). © OpenStreetMap
//! contributors, Open Database License 1.0,
//! <https://www.openstreetmap.org/copyright>; the build's extract is of
//! the snapshot pinned in third_party/openstreetmap, cut to boxes about
//! San Francisco International, Oakland and San José
//! (`//assets/landmarks:regional_maps`). Mapped from imagery, its ends
//! are good to a few metres and its bearings, over runways of two to
//! three kilometres, to a tenth of a degree or so.

use std::fs;

use serde_json::Value;
use airfield::index::{Entry, Index};

/// WGS 84's semi-major axis, m, and first eccentricity squared (NIMA
/// TR8350.2, tables 3.1 and 3.3).
const A: f64 = 6_378_137.0;
const E2: f64 = 6.694_379_990_14e-3;

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn index() -> Index {
    Index::from_json(&read("assets/airports/airports.json")).unwrap()
}

/// North and east of `from` to `to`, m, (lat, lon) in degrees: on the
/// plane touching the ellipsoid at `from`, by its radii of curvature,
/// right to centimetres over an airport.
fn north_east(from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    let phi = from.0.to_radians();
    let w = (1.0 - E2 * phi.sin().powi(2)).sqrt();
    let meridian = A * (1.0 - E2) / w.powi(3);
    let normal = A / w;
    ((to.0 - from.0).to_radians() * meridian, (to.1 - from.1).to_radians() * normal * phi.cos())
}

/// The bearing from `from` to `to`, degrees true.
fn bearing(from: (f64, f64), to: (f64, f64)) -> f64 {
    let (n, e) = north_east(from, to);
    e.atan2(n).to_degrees().rem_euclid(360.0)
}

/// A runway's designators as OpenStreetMap writes them, or the FAA:
/// without the leading zero of `01L`, which the FAA writes.
fn designators(text: &str) -> String {
    text.split('/').map(|end| end.trim_start_matches('0')).collect::<Vec<_>>().join("/")
}

/// The runways OpenStreetMap has in an extract, by designators: every
/// node of the ways tagged `aeroway=runway` with them, a runway being
/// drawn as one way or as several end to end.
fn mapped(path: &str) -> std::collections::HashMap<String, Vec<(f64, f64)>> {
    let map: Value = serde_json::from_str(&read(path)).unwrap();
    let nodes: std::collections::HashMap<i64, (f64, f64)> = map["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| (n["id"].as_i64().unwrap(), (n["lat"].as_f64().unwrap(), n["lon"].as_f64().unwrap())))
        .collect();
    let mut runways = std::collections::HashMap::<String, Vec<(f64, f64)>>::new();
    for way in map["ways"].as_array().unwrap().iter().filter(|w| w["tags"]["aeroway"] == "runway") {
        let Some(name) = way["tags"]["ref"].as_str() else { continue };
        let points = way["nodes"].as_array().unwrap().iter().map(|n| nodes[&n.as_i64().unwrap()]);
        runways.entry(designators(name)).or_default().extend(points);
    }
    runways
}

/// Holds each runway of `entry` to OpenStreetMap's: the same runways,
/// pointing the same way to `degrees`, each end on the mapped line to
/// `across` metres and as far along it as the mapped end to `along`.
/// The mapped runway's ends are its nodes furthest each way along it,
/// and its line the one through them.
fn as_mapped(entry: &Entry, map: &str, degrees: f64, across: f64, along: f64) {
    let mapped = mapped(map);
    for runway in &entry.runways {
        let [a, b] = &runway.ends;
        let name = format!("{} {}/{}", entry.icao, a.id, b.id);
        let (pa, pb) = ((a.lat, a.lon), (b.lat, b.lon));
        let points = mapped
            .get(&designators(&format!("{}/{}", a.id, b.id)))
            .or_else(|| mapped.get(&designators(&format!("{}/{}", b.id, a.id))))
            .unwrap_or_else(|| panic!("{name}: not in OpenStreetMap, which has {:?}", mapped.keys().collect::<Vec<_>>()));
        // The mapped ends: the nodes furthest towards each of ours.
        let (n, e) = north_east(pa, pb);
        let down = |p: &(f64, f64)| {
            let (pn, pe) = north_east(pa, *p);
            pn * n + pe * e
        };
        let ma = *points.iter().min_by(|p, q| down(p).total_cmp(&down(q))).unwrap();
        let mb = *points.iter().max_by(|p, q| down(p).total_cmp(&down(q))).unwrap();
        let (ours, theirs) = (bearing(pa, pb), bearing(ma, mb));
        let off = (ours - theirs + 540.0).rem_euclid(360.0) - 180.0;
        println!("{name}: {ours:.3}° true, OpenStreetMap {theirs:.3}°");
        assert!(off.abs() < degrees, "{name}: {ours:.3}° true, and {theirs:.3}° in OpenStreetMap");
        // Each end against the mapped line: how far off it, and how far
        // along it from the mapped end.
        let (n, e) = north_east(ma, mb);
        let length = n.hypot(e);
        let (un, ue) = (n / length, e / length);
        for (end, mapped_end, sign) in [(pa, ma, 1.0), (pb, mb, -1.0)] {
            let (dn, de) = north_east(ma, end);
            let off_line = de * un - dn * ue;
            let (dn, de) = north_east(mapped_end, end);
            let down = sign * (dn * un + de * ue);
            println!("  {:.7},{:.7}: {off_line:+.2} m across, {down:+.2} m along from the mapped end", end.0, end.1);
            assert!(off_line.abs() < across, "{name}: an end {off_line:.2} m off the mapped line");
            assert!(down.abs() < along, "{name}: an end {down:.2} m from the mapped end");
        }
    }
}

#[test]
fn san_francisco_oakland_and_san_jose_are_where_openstreetmap_has_them() {
    let index = index();
    for (code, map, runways) in [
        ("KSFO", "assets/landmarks/maps/ksfo_map.osm.json", 4),
        ("KOAK", "assets/landmarks/maps/koak_map.osm.json", 4),
        ("KSJC", "assets/landmarks/maps/ksjc_map.osm.json", 2),
    ] {
        let entry = index.entry(code).unwrap_or_else(|| panic!("{code} is not in the index"));
        assert_eq!(entry.runways.len(), runways, "{code}");
        // Found: 0.04° at most between the bearings, 1.6 m at most off
        // the mapped line, and the ends within 3 m of the mapped ends
        // but for two, 10 and 11 m (San Francisco's 01L, Oakland's 28R),
        // where the way stops short of the end or runs on.
        as_mapped(entry, map, 0.05, 2.0, 12.0);
    }
}

/// The airports modelled have their runways in files of their own, from
/// the same record by the way the airport is measured
/// (`landmark::airport`): the index has them where those do, to the
/// centimetre it is rounded to.
#[test]
fn the_airports_modelled_are_where_their_own_records_have_them() {
    let index = index();
    for name in ["kpao", "ksql", "ksfo", "koak", "ksjc"] {
        let own = airfield::airport::Airport::from_json(&read(&format!("assets/airports/{name}.runways.json"))).unwrap();
        let code = name.to_uppercase();
        let indexed = index.airport(&code).unwrap_or_else(|| panic!("{code} is not in the index"));
        assert_eq!((indexed.ident.as_str(), indexed.name.as_str()), (own.ident.as_str(), own.name.as_str()));
        assert_eq!(indexed.runways.len(), own.runways.len(), "{code}");
        for (a, b) in indexed.runways.iter().zip(&own.runways) {
            assert!((a.width - b.width).abs() < 0.01, "{code}: {} m wide, and {} m", a.width, b.width);
            for (a, b) in a.ends.iter().zip(&b.ends) {
                let (n, e) = north_east((b.lat, b.lon), (a.lat, a.lon));
                assert_eq!(a.id, b.id);
                assert!(n.hypot(e) < 0.01, "{code} {}: {:.3} m from its own record", a.id, n.hypot(e));
                assert!((a.displaced - b.displaced).abs() < 0.01, "{code} {}", a.id);
            }
        }
    }
}

/// Every airport has a code of four capital letters and a runway, every
/// end is surveyed to WGS 84 within the conterminous United States, its
/// height within reason of the ellipsoid there, and the whole is small
/// enough to fetch when the menu opens.
#[test]
fn the_index_is_of_every_airport_it_can_be_and_small() {
    let index = index();
    assert_eq!(index.source, "FAA NASR 2026/11/26");
    // 2,727 facilities with a location indicator in the cycle; less the
    // heliports, seaplane bases, those outside the conterminous states
    // and those without a runway's ends.
    assert!((2200..2400).contains(&index.airports.len()), "{} airports", index.airports.len());
    for entry in &index.airports {
        assert_eq!(airfield::index::code(&entry.icao).as_deref(), Some(entry.icao.as_str()));
        assert!(!entry.runways.is_empty(), "{}", entry.icao);
        for end in entry.runways.iter().flat_map(|r| &r.ends) {
            assert!((24.0..50.0).contains(&end.lat) && (-125.0..-66.0).contains(&end.lon), "{} {}: {}, {}", entry.icao, end.id, end.lat, end.lon);
            // The geoid is 8 to 53 m below the ellipsoid across the
            // states; the lowest airport, Furnace Creek in Death
            // Valley, is at -210 ft, the highest, Leadville, at 9,934.
            assert!((-110.0..3100.0).contains(&end.height), "{} {}: {} m", entry.icao, end.id, end.height);
        }
    }
    for code in ["KPAO", "KSQL", "KSFO", "KOAK", "KSJC", "KHAF", "KNUQ", "KLVK", "KTRK", "KJFK", "KLXV"] {
        assert!(index.entry(code).is_some(), "{code} is not in the index");
    }
    // Not in GEOID18's reach, nor NAD 83(2011): Anchorage, Honolulu.
    for code in ["PANC", "PHNL"] {
        assert!(index.entry(code).is_none(), "{code} is in the index");
    }
    let bytes = fs::metadata("assets/airports/airports.json").unwrap().len();
    assert!(bytes < 1_000_000, "{bytes} bytes");
}
