//! The parked light aircraft as built, against the map about each airfield and
//! the FAA's records of airports.
use std::{collections::{BTreeMap, BTreeSet}, fs};

use geodesy::{Geodetic, to_ecef};
use glam::DVec2;
use landmark_format::{index::Entry, plan::Plan};
use landmark_records::osm::{Extract, Way};
use serde_json::Value;

/// The north edge of the region's terrain, degrees: an airfield on it can
/// have its aprons beyond (`BAY_AREA_BOX`).
const NORTH: f64 = 38.671875;

fn json<T: serde::de::DeserializeOwned>(path: &str) -> T {
    serde_json::from_slice(&fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
}

fn airfields() -> Vec<Extract> {
    json("assets/landmarks/light_aircraft.airfields.json")
}

/// The aircraft of each airfield.
fn survey() -> BTreeMap<usize, Vec<Value>> {
    let mut fields: BTreeMap<usize, Vec<Value>> = BTreeMap::new();
    for one in json::<Vec<Value>>("assets/landmarks/light_aircraft.survey.json") {
        fields.entry(one["airfield"].as_u64().unwrap() as usize).or_default().push(one);
    }
    fields
}

struct Flat<'a>(&'a Extract, Plan);

impl Flat<'_> {
    fn of(map: &Extract) -> Flat<'_> {
        Flat(map, Plan::at(Geodetic::from_degrees(map.bounds.south, map.bounds.west, 0.0)))
    }

    fn at(&self, lat: f64, lon: f64) -> DVec2 {
        self.1.of(to_ecef(Geodetic::from_degrees(lat, lon, 0.0))).truncate()
    }

    fn lines(&self, wanted: impl Fn(&Way) -> bool) -> Vec<Vec<DVec2>> {
        self.0.ways.iter().filter(|w| wanted(w)).filter_map(|w| self.0.line(w)).map(|l| l.into_iter().map(|(lat, lon)| self.at(lat, lon)).collect()).collect()
    }

    /// Places all over an aircraft: the corners of its outline and between.
    fn parts(&self, one: &Value) -> Vec<Vec<DVec2>> {
        one["outline"].as_array().unwrap().iter().map(|part| part.as_array().unwrap().iter().map(|p| self.at(p[0].as_f64().unwrap(), p[1].as_f64().unwrap())).collect()).collect()
    }
}

fn is(way: &Way, key: &str, value: &str) -> bool {
    way.tags.get(key).is_some_and(|v| v == value)
}

fn to_line(p: DVec2, line: &[DVec2]) -> f64 {
    line.windows(2).map(|s| {
        let d = s[1] - s[0];
        p.distance(s[0] + d * ((p - s[0]).dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0))
    }).fold(f64::INFINITY, f64::min)
}

/// By the angle that the ring goes round the place.
fn within(p: DVec2, ring: &[DVec2]) -> bool {
    ring.windows(2).map(|s| (s[0] - p).angle_to(s[1] - p)).sum::<f64>().abs() > 3.0
}

/// Whether two convex outlines are apart: a side of one has the other beyond.
fn apart(a: &[DVec2], b: &[DVec2]) -> bool {
    let beyond = |a: &[DVec2], b: &[DVec2]| (0..a.len()).any(|n| {
        let out = (a[(n + 1) % a.len()] - a[n]).perp();
        let reach = |ring: &[DVec2]| ring.iter().map(|p| p.dot(out)).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| (l.min(v), h.max(v)));
        let ((al, ah), (bl, bh)) = (reach(a), reach(b));
        ah < bl || bh < al
    });
    beyond(a, b) || beyond(b, a)
}

#[test]
fn light_aircraft_are_clear_of_what_the_map_has() {
    let maps = airfields();
    let mut nearest = [f64::INFINITY; 3];
    for (field, aircraft) in survey() {
        let flat = Flat::of(&maps[field]);
        let runways = flat.lines(|w| is(w, "aeroway", "runway"));
        let taxiways = flat.lines(|w| (is(w, "aeroway", "taxiway") || is(w, "aeroway", "taxilane")) && !w.tags.contains_key("abandoned"));
        let buildings = flat.lines(|w| w.tags.get("building").is_some_and(|b| b != "no"));
        let helipads = flat.lines(|w| is(w, "aeroway", "helipad"));
        // An apron can be a relation of its edges.
        let edges: BTreeSet<i64> = maps[field].relations.iter().filter(|r| r.tags.get("aeroway").is_some_and(|a| a == "apron")).flat_map(|r| r.members.iter().map(|m| m.id)).collect();
        let aprons = flat.lines(|w| is(w, "aeroway", "apron") || edges.contains(&w.id));
        let tiedowns: Vec<DVec2> = maps[field].nodes.iter().filter(|n| n.tags.get("aeroway").is_some_and(|a| a == "parking_position")).map(|n| flat.at(n.lat, n.lon)).collect();
        let parts: Vec<Vec<Vec<DVec2>>> = aircraft.iter().map(|one| flat.parts(one)).collect();
        for (n, one) in parts.iter().enumerate() {
            let what = || format!("airfield {field}: {} of {}", aircraft[n]["kind"], aircraft[n]["of"]);
            let corners: Vec<DVec2> = one.iter().flatten().copied().collect();
            let near = |lines: &[Vec<DVec2>]| corners.iter().flat_map(|&c| lines.iter().map(move |l| to_line(c, l))).fold(f64::INFINITY, f64::min);
            for (nearest, lines) in nearest.iter_mut().zip([&runways, &taxiways, &helipads]) {
                *nearest = nearest.min(near(lines));
            }
            // Half of the narrowest safety area of a runway, and half of
            // the span of an aircraft on the taxilane beside.
            assert!(near(&runways) > 18.0, "{}: on a runway's safety area", what());
            assert!(near(&taxiways) > 5.5, "{}: on a taxiway", what());
            assert!(near(&helipads) > 14.0, "{}: at a helipad", what());
            assert!(!corners.iter().any(|&c| buildings.iter().chain(&helipads).any(|b| within(c, b))), "{}: in a building", what());
            let middle = corners.iter().sum::<DVec2>() / corners.len() as f64;
            assert!(aprons.iter().any(|a| within(middle, a)) || tiedowns.iter().any(|t| t.distance(middle) < 4.0), "{}: on no apron", what());
            for (m, other) in parts.iter().enumerate().skip(n + 1) {
                assert!(one.iter().all(|a| other.iter().all(|b| apart(a, b))), "{}: in {} of {}", what(), aircraft[m]["kind"], aircraft[m]["of"]);
            }
        }
    }
    println!("nearest to a runway, a taxiway and a helipad's middle line: {nearest:.1?} m");
}

/// Every airport whose record says that it has tie-downs and whose map has a
/// paved apron has light aircraft, and none whose record says that it has not.
#[test]
fn an_airport_with_tie_downs_has_light_aircraft() {
    let maps = airfields();
    let survey = survey();
    let bytes = fs::read(std::env::var("APT_BASE").unwrap()).unwrap();
    let text: String = bytes.iter().map(|&b| b as char).collect();
    let mut table = csv::Reader::from_reader(text.as_bytes());
    let heads = table.headers().unwrap().clone();
    let of = |row: &csv::StringRecord, name: &str| row[heads.iter().position(|h| h == name).unwrap()].to_string();
    let (mut with, mut empty) = (0, Vec::new());
    for row in table.records().map(Result::unwrap).filter(|r| of(r, "SITE_TYPE_CODE") == "A") {
        let (lat, lon): (f64, f64) = (of(&row, "LAT_DECIMAL").parse().unwrap(), of(&row, "LONG_DECIMAL").parse().unwrap());
        if lat > NORTH {
            continue;
        }
        let Some(field) = maps.iter().position(|m| m.bounds.contains(lat, lon)) else { continue };
        let held = survey.get(&field).map_or(0, Vec::len);
        // The armed forces' part of a shared airfield is not told apart.
        if maps[field].ways.iter().any(|w| is(w, "aeroway", "aerodrome") && w.tags.get("aerodrome:type").is_some_and(|t| t.contains("military"))) {
            assert_eq!(held, 0);
            continue;
        }
        let apron = maps[field].ways.iter().any(|w| is(w, "aeroway", "apron") && w.tags.get("surface").is_none_or(|s| ["asphalt", "concrete", "paved"].contains(&s.as_str())));
        match of(&row, "TRNS_STRG_TIE_FLAG").as_str() {
            "N" => assert_eq!(held, 0, "{} has no tie-downs", of(&row, "ARPT_ID")),
            "Y" if apron && held == 0 => empty.push(of(&row, "ARPT_ID")),
            "Y" if apron => with += 1,
            _ => {}
        }
    }
    println!("{with} airports with aircraft; empty: {empty:?}");
    assert!(with > 30);
    assert!(empty.is_empty(), "{empty:?}");
}

#[test]
fn light_aircraft_of_a_type_share_their_files() {
    let entries: Vec<Entry> = json("assets/landmarks/light_aircraft.entries.json");
    let files: BTreeSet<Vec<&str>> = entries.iter().map(|e| e.levels.iter().map(|l| l.path.as_str()).collect()).collect();
    let copies: usize = entries.iter().map(|e| e.copies.as_ref().unwrap().at.len()).sum();
    assert_eq!(copies, survey().values().map(Vec::len).sum::<usize>());
    assert_eq!(files.len(), 3);
}
