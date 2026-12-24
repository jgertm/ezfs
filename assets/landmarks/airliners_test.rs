//! The airliners as built on the stands of each airport that has them: their sizes
//! against the makers', where they stand against the map, and what each
//! level of detail costs.
use std::fs;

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

fn survey(airport: &str) -> Vec<Value> {
    serde_json::from_str(&read(&format!("assets/landmarks/{airport}_airliners.survey.json"))).unwrap()
}

fn level(entry: &Entry, n: usize) -> PlacedLevel {
    PlacedLevel::decode(&fs::read(&entry.levels[n].path).unwrap()).unwrap()
}

/// The makers' length, span and height, m, and the most a drawing's
/// loading moves the height (landmark/airliners/kinds.rs).
const SIZES: [(&str, [f32; 3]); 4] = [("E175", [31.68, 28.65, 9.86]), ("737-800", [39.47, 35.79, 12.55]), ("787-9", [62.81, 60.12, 17.02]), ("777-300ER", [73.86, 64.80, 18.5])];

#[test]
fn every_level_has_the_makers_size() {
    let entries = entries("ksfo");
    for (kind, size) in SIZES {
        let entry = entries.iter().find(|e| e.name.ends_with(kind)).unwrap_or_else(|| panic!("no {kind}"));
        let mut before = u64::MAX;
        for (n, listed) in entry.levels.iter().enumerate() {
            let placed = level(entry, n);
            let mesh = placed.model.mesh();
            let bounds = mesh.vertices.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(low, high), v| (low.min(v.position), high.max(v.position)));
            let built = (bounds.1 - Vec3::new(bounds.0.x, bounds.0.y, 0.0)).to_array();
            for (built, given) in built.into_iter().zip(size) {
                assert!((built - given).abs() < 0.05 + listed.tolerance as f32, "{kind} level {n}: {built} m, the maker's {given} m");
            }
            // The wheels are on the ground; the two coarse levels, drawn from
            // about a kilometre, end at the engines and at the belly.
            assert!(bounds.0.z.abs() < if n < 2 { 0.05 + listed.tolerance as f32 } else { 2.5 }, "{kind} level {n}: its lowest place is {} m up", bounds.0.z);
            let triangles = mesh.indices.len() as u64 / 3;
            println!("{kind} level {n}: {triangles} triangles");
            assert!(triangles * 5 < before.saturating_mul(4), "{kind} level {n}: {triangles} triangles after {before}");
            before = triangles;
        }
        assert!(before <= 60, "{kind}: {before} triangles in the coarsest level");
    }
}

#[test]
fn the_gates_are_nearly_full() {
    for (airport, least, wide) in [("ksfo", 130, 20), ("koak", 50, 0), ("ksjc", 30, 0)] {
        let survey = survey(airport);
        let widebodies = survey.iter().filter(|a| a["span"].as_f64().unwrap() > 52.0).count();
        assert!(survey.len() >= least && widebodies >= wide, "{airport}: {} airliners, {widebodies} of them wide", survey.len());
        let placed: usize = entries(airport).iter().map(|e| level(e, 0).placements.len()).sum();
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
        for entry in entries(airport) {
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
