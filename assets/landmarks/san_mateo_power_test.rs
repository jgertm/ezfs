//! The power line beside the San Mateo Bridge as delivered: its lights
//! are on drawn towers, its towers are as tall as the FAA lists them,
//! and its wires clear the ship channel as the Coast Pilot says.
use glam::DVec3;
use landmark::{index::Index, mesh::Model};
use lights::Set;
use serde_json::Value;
use std::{env, fs};

const FOOT: f64 = 0.3048;

fn models(level: usize) -> Vec<Model> {
    let index = Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let line: Vec<_> = index.landmarks.iter().filter(|e| e.name.starts_with("San Mateo power line ")).collect();
    assert_eq!(line.len(), 6);
    line.iter().map(|e| Model::decode(&fs::read(&e.levels[level].path).unwrap()).unwrap()).collect()
}

fn vertices(level: usize) -> Vec<DVec3> {
    models(level).iter().flat_map(|m| m.mesh().vertices.into_iter().map(|v| m.origin + v.position.as_dvec3())).collect()
}

fn towers() -> Vec<Value> {
    let survey: Value = serde_json::from_slice(&fs::read("assets/landmarks/san_mateo_power.survey.json").unwrap()).unwrap();
    survey["towers"].as_array().unwrap().clone()
}

/// How far two points are apart along the ground.
fn apart(a: DVec3, b: DVec3) -> f64 {
    let level = |p| geodesy::to_ecef(geodesy::Geodetic { height: 0.0, ..geodesy::from_ecef(p) });
    level(a).distance(level(b))
}

fn height(p: DVec3) -> f64 {
    geodesy::from_ecef(p).height
}

/// Read from the FAA's file here: every lit tower in the box of the
/// crossing has all its lights inside a drawn tower, the highest at its
/// top, at every level of detail.
#[test]
fn no_light_of_the_line_hovers() {
    let text: String = fs::read(env::var("DOF").unwrap()).unwrap().iter().map(|&b| b as char).collect();
    let degrees = |s: &str, d: usize| s[..d].parse::<f64>().unwrap() + s[d + 1..d + 3].parse::<f64>().unwrap() / 60.0 + s[d + 4..d + 9].parse::<f64>().unwrap() / 3600.0;
    let lit: Vec<(&str, f64)> = text
        .lines()
        .filter(|l| l.starts_with("06-") && l.len() > 96 && l[62..80].trim() == "T-L TWR" && "RDS".contains(&l[95..96]))
        .filter(|l| (37.570..37.619).contains(&degrees(&l[35..47], 2)) && (122.149..122.267).contains(&degrees(&l[48..61], 3)))
        .map(|l| (&l[..9], l[83..88].trim().parse::<f64>().unwrap() * FOOT))
        .collect();
    assert_eq!(lit.len(), 17, "{lit:?}");
    let set: Set = serde_json::from_slice(&fs::read("assets/landmarks/obstacles.lights.json").unwrap()).unwrap();
    let towers = towers();
    for level in 0..5 {
        let drawn = vertices(level);
        for &(number, tall) in &lit {
            let lights: Vec<_> = set.lights.iter().filter(|l| l.what.contains(number)).collect();
            assert_eq!(lights.len(), 2, "{number}");
            let at = |l: &lights::Light| DVec3::from_array(l.at);
            let near: Vec<f64> = drawn.iter().filter(|v| apart(**v, at(lights[0])) < 10.0).map(|v| height(*v)).collect();
            let top = near.iter().copied().fold(f64::MIN, f64::max);
            let ground = towers.iter().find(|t| t["obstacle"] == number).unwrap()["ground"].as_f64().unwrap();
            assert!((top - ground - tall).abs() < 0.6, "{number} stands {:.1} m at level {level}, the FAA lists {tall:.1} m", top - ground);
            let highest = lights.iter().map(|l| height(at(l))).fold(f64::MIN, f64::max);
            assert!((highest - top).abs() < 0.6, "{number}'s light is at {highest:.1} m, its top at {top:.1} m");
            assert!(lights.iter().all(|l| !l.ground && apart(at(l), at(lights[0])) < 0.1));
        }
    }
}

/// The Coast Pilot 7, chapter 7: "An overhead power cable with a
/// clearance of 160 feet over the main channel crosses the bay just
/// south of the bridge." A charted clearance is the least, so the drawn
/// wires, at no special heat, are above it, but not far.
#[test]
fn the_wires_clear_the_ship_channel_as_charted() {
    let towers = towers();
    let place = |number: &str| {
        let t = towers.iter().find(|t| t["obstacle"] == number).unwrap();
        let f = |k: &str| t[k].as_f64().unwrap();
        geodesy::to_ecef(geodesy::Geodetic::from_degrees(f("lat"), f("lon"), f("ground")))
    };
    let (a, b) = (place("06-000132"), place("06-000774"));
    let water = height(a);
    let middle = (a + b) / 2.0;
    let lowest = vertices(0).into_iter().filter(|v| apart(*v, middle) < 200.0).map(|v| height(v) - water).fold(f64::MAX, f64::min);
    assert!((160.0..180.0).contains(&(lowest / FOOT)), "the wires are {:.0} ft above the water", lowest / FOOT);
}

/// Heights below tower 06-000775's top of its six wires at the lowest
/// point of the next span, from the 2025 lidar (san_mateo_power.json).
/// Within 1 m: the two wires of a pair of arms differ by up to 1.1 m in
/// the survey and not in the model.
#[test]
fn a_surveyed_span_hangs_as_the_lidar_has_it() {
    let towers = towers();
    let n = towers.iter().position(|t| t["obstacle"] == "06-000775").unwrap();
    let place = |t: &Value, up: f64| {
        let f = |k: &str| t[k].as_f64().unwrap();
        geodesy::to_ecef(geodesy::Geodetic::from_degrees(f("lat"), f("lon"), f("ground") + up))
    };
    let top = place(&towers[n], towers[n]["height"].as_f64().unwrap());
    let next = place(&towers[n + 1], 0.0);
    // The lowest point of each wire of that span.
    let mut lowest: Vec<f64> = models(0)
        .iter()
        .flat_map(|m| m.sweeps.iter().filter(|s| s.rings.len() > 2).map(|s| s.rings.iter().map(|r| m.origin + r.anchor.as_dvec3()).collect::<Vec<_>>()))
        .filter(|w| apart(w[0], top) < 10.0 && apart(w[w.len() - 1], next) < 10.0)
        .map(|w| height(top) - w.iter().map(|p| height(*p)).fold(f64::MAX, f64::min))
        .collect();
    lowest.sort_by(f64::total_cmp);
    let surveyed = [34.10, 33.19, 29.37, 28.28, 24.00, 23.35].map(|z| 66.16 - z);
    assert_eq!(lowest.len(), 6);
    for (drawn, surveyed) in lowest.iter().zip(surveyed) {
        assert!((drawn - surveyed).abs() < 1.0, "a wire hangs {drawn:.1} m below the top, the survey has {surveyed:.1} m");
    }
}
