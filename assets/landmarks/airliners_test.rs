//! The airliners and jet bridges as built at each airport that has them: their
//! sizes against the makers', where they stand against the map, and what
//! each level of detail costs.
use std::{collections::BTreeSet, fs};

use geodesy::{Geodetic, to_ecef};
use glam::{DVec2, DVec3, Vec3};
use landmark_format::{
    index::Entry,
    mesh::PlacedLevel,
    plan::Plan,
};
use landmark_records::osm::Extract;
use serde_json::Value;

const AIRPORTS: [&str; 3] = ["ksfo", "koak", "ksjc"];

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn entries(airport: &str) -> Vec<Entry> {
    serde_json::from_str(&read(&format!("assets/landmarks/{airport}_airliners.entries.json"))).unwrap()
}

fn airliners(airport: &str) -> Vec<Entry> {
    entries(airport).into_iter().filter(|e| !e.name.ends_with(BRIDGES)).collect()
}

const BRIDGES: &str = "jet bridges";

fn bridges(airport: &str) -> Vec<Value> {
    serde_json::from_str(&read(&format!("assets/landmarks/{airport}_airliners.bridges.json"))).unwrap()
}

fn survey(airport: &str) -> Vec<Value> {
    serde_json::from_str(&read(&format!("assets/landmarks/{airport}_airliners.survey.json"))).unwrap()
}

fn level(entry: &Entry, n: usize) -> PlacedLevel {
    entry.decode(&fs::read(&entry.levels[n].path).unwrap()).unwrap()
}

/// The makers' length, span and height, m: the 737's of Boeing D6-58325-7,
/// 2.2.6; the CRJ-700's of Bombardier CSP B-020, 00-02-02, figure 1; the
/// others' in landmark/airliners/kinds.rs.
const SIZES: [(&str, [f32; 3]); 4] = [("737-800", [39.47, 35.79, 12.55]), ("CRJ-700", [32.48, 23.25, 7.51]), ("787-9", [62.81, 60.12, 17.02]), ("777-300ER", [73.86, 64.80, 18.5])];

/// The page has one copy of a playable airliner's files for every livery and
/// airport, and paints and places it by the list.
#[test]
fn airliners_of_a_type_share_their_files() {
    let all: Vec<Entry> = ["ksfo", "koak", "ksjc"].into_iter().flat_map(entries).collect();
    for kind in ["737-800", "CRJ-700"] {
        let of: Vec<&Entry> = all.iter().filter(|e| e.name.ends_with(kind)).collect();
        let files: BTreeSet<Vec<&str>> = of.iter().map(|e| e.levels.iter().map(|l| l.path.as_str()).collect()).collect();
        let painted: BTreeSet<Vec<u8>> = of.iter().map(|e| level(e, 1).faces.vertices.iter().map(|v| v.material).collect()).collect();
        println!("{kind}: {} landmarks, {} liveries", of.len(), painted.len());
        assert_eq!(files.len(), 1);
        assert_eq!(painted.len(), 4);
        assert!(of.iter().all(|e| level(e, 0).placements.len() as u64 * level(e, 0).mesh().indices.len() as u64 == 3 * e.levels[0].triangles));
    }
}

#[test]
fn every_level_has_the_makers_size() {
    let entries = entries("ksfo");
    for (kind, size) in SIZES {
        let entry = entries.iter().find(|e| e.name.ends_with(kind)).unwrap_or_else(|| panic!("no {kind}"));
        let mut before = u64::MAX;
        for (n, listed) in entry.levels.iter().enumerate() {
            let placed = level(entry, n);
            let mesh = placed.mesh();
            let bounds = mesh.vertices.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(low, high), v| (low.min(v.position), high.max(v.position)));
            let built = (bounds.1 - Vec3::new(bounds.0.x, bounds.0.y, 0.0)).to_array();
            for (built, given) in built.into_iter().zip(size) {
                assert!((built - given).abs() < 0.05 + listed.tolerance as f32, "{kind} level {n}: {built} m, the maker's {given} m");
            }
            // The wheels are on the ground; the coarse levels, drawn from
            // about a kilometre, end at the engines and at the belly.
            assert!(bounds.0.z.abs() < if listed.tolerance < 0.5 { 0.05 + listed.tolerance as f32 } else { 2.5 }, "{kind} level {n}: its lowest place is {} m up", bounds.0.z);
            let triangles = mesh.indices.len() as u64 / 3;
            println!("{kind} level {n}: {triangles} triangles");
            assert!(triangles * 5 < before.saturating_mul(4), "{kind} level {n}: {triangles} triangles after {before}");
            before = triangles;
        }
        assert!(before <= 320, "{kind}: {before} triangles in the coarsest level");
    }
}

#[test]
fn the_gates_are_nearly_full() {
    for (airport, least, wide) in [("ksfo", 130, 20), ("koak", 50, 0), ("ksjc", 30, 0)] {
        let survey = survey(airport);
        let widebodies = survey.iter().filter(|a| a["span"].as_f64().unwrap() > 52.0).count();
        assert!(survey.len() >= least && widebodies >= wide, "{airport}: {} airliners, {widebodies} of them wide", survey.len());
        let placed: usize = airliners(airport).iter().map(|e| level(e, 0).placements.len()).sum();
        assert_eq!(placed, survey.len(), "{airport}");
    }
}

fn distance(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let d = b - a;
    p.distance(a + d * ((p - a).dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0))
}

/// ICAO Annex 14, volume I, 3.13.7: 4.5 m about an airliner of code letter
/// C, 7.5 m about one of D to F; table 3-1: 22.5 m to a taxilane's middle.
#[test]
fn airliners_are_clear_of_each_other_and_of_the_taxiways() {
    for airport in AIRPORTS {
        let map = Extract::from_json(&read(&format!("assets/landmarks/maps/{airport}_map.osm.json"))).unwrap();
        let plan = Plan::at(Geodetic::from_degrees(map.bounds.south, map.bounds.west, 0.0));
        let flat = |lat: f64, lon: f64| plan.of(to_ecef(Geodetic::from_degrees(lat, lon, 0.0))).truncate();
        let survey = survey(airport);
        // The corners of each and the places along its sides, 1 m apart.
        let outlines: Vec<Vec<DVec2>> = survey
            .iter()
            .map(|a| {
                let parts: Vec<Vec<[f64; 2]>> = serde_json::from_value(a["outline"].clone()).unwrap();
                parts
                    .iter()
                    .flat_map(|part| {
                        let part: Vec<DVec2> = part.iter().map(|p| flat(p[0], p[1])).collect();
                        (0..part.len()).flat_map(|n| {
                            let (a, b) = (part[n], part[(n + 1) % part.len()]);
                            let steps = a.distance(b).ceil().max(1.0);
                            (0..steps as usize).map(move |k| a.lerp(b, k as f64 / steps))
                        }).collect::<Vec<_>>()
                    })
                    .collect()
            })
            .collect();
        let middle = |line: &[DVec2]| line.iter().sum::<DVec2>() / line.len() as f64;
        for (n, a) in outlines.iter().enumerate() {
            for (m, b) in outlines.iter().enumerate().skip(n + 1) {
                if middle(a).distance(middle(b)) > 90.0 {
                    continue;
                }
                let gap = a.iter().flat_map(|p| b.iter().map(move |q| p.distance(*q))).fold(f64::INFINITY, f64::min);
                let least = survey[n]["clearance"].as_f64().unwrap().max(survey[m]["clearance"].as_f64().unwrap());
                assert!(gap > least - 0.1, "{airport}: {gap:.1} m between the airliners of ways {} and {}", survey[n]["way"], survey[m]["way"]);
            }
        }
        for way in map.ways.iter().filter(|w| w.tags.get("aeroway").is_some_and(|a| a == "taxiway" || a == "taxilane" || a == "runway")) {
            let Some(line) = map.line(way) else { continue };
            let line: Vec<DVec2> = line.into_iter().map(|(lat, lon)| flat(lat, lon)).collect();
            for (n, outline) in outlines.iter().enumerate() {
                let near = outline.iter().flat_map(|&p| line.windows(2).map(move |s| distance(p, s[0], s[1]))).fold(f64::INFINITY, f64::min);
                assert!(near > 22.4, "{airport}: the airliner of way {} is {near:.1} m from way {}", survey[n]["way"], way.id);
            }
        }
    }
}

#[test]
fn each_stands_where_the_survey_has_it() {
    for airport in AIRPORTS {
        let mut stood: Vec<DVec3> = Vec::new();
        for entry in airliners(airport) {
            let placed = level(&entry, 3);
            stood.extend(placed.placements.iter().map(|p| placed.model.origin + p.translation.as_dvec3()));
            for p in &placed.placements {
                let up = (placed.model.origin + p.translation.as_dvec3()).normalize();
                assert!((p.rotation * Vec3::Z).as_dvec3().dot(up) > 0.9995, "{}: an airliner leans", entry.name);
            }
        }
        for a in survey(airport) {
            let [lat, lon, ground] = ["lat", "lon", "ground"].map(|k| a[k].as_f64().unwrap());
            let at = to_ecef(Geodetic::from_degrees(lat, lon, ground));
            assert!(stood.iter().any(|p| p.distance(at) < 0.01), "{airport}: way {}", a["way"]);
        }
    }
}

/// The sills of the doors that a bridge serves, m, with the most and the
/// least that a load makes them, from the makers' tables: Boeing D6-58325-7,
/// 2.3.3; Bombardier CSP B-020, door clearances, table 1, which has one
/// number; the others' in landmark/airliners/kinds.rs.
const SILLS: [(&str, &[[f64; 2]]); 4] = [("737-800", &[[2.59, 2.74]]), ("CRJ-700", &[[1.73, 1.73]]), ("787-9", &[[4.24, 4.80], [4.42, 4.80]]), ("777-300ER", &[[4.80, 5.13], [4.92, 5.20]])];

/// Oshkosh AeroTech's sheet: 12.46 m is its shortest bridge drawn in, 47.21
/// its longest drawn out. FAA AC 150/5220-21C: a ramp is 1 in 12 at most.
#[test]
fn jet_bridges_meet_the_doors() {
    for (airport, least, docked) in [("ksfo", 120, 95), ("koak", 27, 23), ("ksjc", 34, 32)] {
        let map = Extract::from_json(&read(&format!("assets/landmarks/maps/{airport}_map.osm.json"))).unwrap();
        let plan = Plan::at(Geodetic::from_degrees(map.bounds.south, map.bounds.west, 0.0));
        let flat = |lat: f64, lon: f64| plan.of(to_ecef(Geodetic::from_degrees(lat, lon, 0.0))).truncate();
        let parked: Vec<(Value, Vec<Vec<DVec2>>)> = survey(airport)
            .into_iter()
            .map(|a| {
                let parts: Vec<Vec<[f64; 2]>> = serde_json::from_value(a["outline"].clone()).unwrap();
                (a, parts.iter().map(|part| part.iter().map(|p| flat(p[0], p[1])).collect()).collect())
            })
            .collect();
        let far = |p: DVec2, parts: &[Vec<DVec2>]| parts.iter().flat_map(|part| (0..part.len()).map(move |n| distance(p, part[n], part[(n + 1) % part.len()]))).fold(f64::INFINITY, f64::min);
        let bridges = bridges(airport);
        assert!(bridges.len() >= least, "{airport}: {} jet bridges", bridges.len());
        assert!(bridges.iter().filter(|b| !b["serves"].is_null()).count() >= docked, "{airport}");
        for b in &bridges {
            let way = b["way"].as_i64().unwrap();
            let place = |key: &str| {
                let [lat, lon, up] = [0, 1, 2].map(|n| b[key][n].as_f64().unwrap());
                (flat(lat, lon), up)
            };
            let ((rotunda, gate), (end, sill)) = (place("rotunda"), place("end"));
            let length = b["length"].as_f64().unwrap();
            assert!((12.45..47.22).contains(&length), "{airport}, way {way}: {length:.1} m long");
            assert!((gate - sill).abs() < length / 12.0, "{airport}, way {way}: {:.1} m in {length:.1} m", gate - sill);
            let line: Vec<DVec2> = map.line(map.way(way).unwrap()).unwrap().into_iter().map(|(lat, lon)| flat(lat, lon)).collect();
            assert!(line.windows(2).any(|s| distance(rotunda, s[0], s[1]) < 0.1), "{airport}, way {way}: its rotunda is off the mapped line");
            for (a, parts) in &parked {
                let serves = b["serves"][0] == a["way"];
                if serves {
                    let door = b["serves"][1].as_u64().unwrap() as usize;
                    let [low, high] = SILLS.iter().find(|s| a["kind"] == s.0).unwrap().1[door];
                    // The apron slopes under an airliner.
                    let up = sill - a["ground"].as_f64().unwrap();
                    assert!((low - 0.5..high + 0.5).contains(&up), "{airport}, way {way}: its floor is {up:.2} m up, the sill {low} to {high}");
                    assert!(far(end, parts) < 0.6, "{airport}, way {way}: its cab is {:.1} m from the airliner", far(end, parts));
                }
                // Up to the cab, nothing of the tunnel is under an airliner.
                let gap = (0..=17).map(|n| far(rotunda.lerp(end, f64::from(n) / 21.0), parts)).fold(f64::INFINITY, f64::min);
                assert!(gap > if serves { 0.5 } else { 3.0 }, "{airport}, way {way}: {gap:.1} m from the airliner of way {}", a["way"]);
            }
        }
        for entry in entries(airport).iter().filter(|e| e.name.ends_with(BRIDGES)) {
            let triangles: Vec<u64> = entry.levels.iter().map(|l| l.triangles).collect();
            assert!(triangles.windows(2).all(|w| w[1] * 4 < w[0] * 3), "{}: {triangles:?}", entry.name);
        }
    }
}
