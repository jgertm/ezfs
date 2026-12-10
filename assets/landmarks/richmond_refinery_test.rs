//! The Richmond refinery as delivered against its sources: the tanks
//! against the map's outlines, read here on their own, and the tallest
//! stack against the FAA's Digital Obstacle File.
use glam::DVec3;
use landmark::{index::Index, mesh::PlacedLevel};
use lights::{Fixture, Set};
use serde_json::Value;
use std::{env, fs};

const BOUNDS: [f64; 4] = [37.915, -122.425, 37.970, -122.360];
const FOOT: f64 = 0.3048;

fn index() -> Index {
    Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap()
}

fn json(path: &str) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// Every copy of a delivered level: the ECEF place of its foot and of
/// its unit shape's top, and its scale across.
fn copies(level: &PlacedLevel) -> Vec<(DVec3, DVec3, f64)> {
    level
        .placements
        .iter()
        .map(|p| {
            let at = |z: f32| level.model.origin + p.point(glam::Vec3::Z * z).as_dvec3();
            (at(0.0), at(1.0), f64::from(p.scale.x))
        })
        .collect()
}

fn levels(name: &str) -> Vec<PlacedLevel> {
    let entry = index().landmarks.into_iter().find(|e| e.name == name).unwrap_or_else(|| panic!("no {name}"));
    entry.levels.iter().map(|l| PlacedLevel::decode(&fs::read(&l.path).unwrap()).unwrap()).collect()
}

/// Every tank of a delivered level: the ECEF place of its foot, its
/// radius, and its shell's finish. A tank's shell is the one sweep
/// that starts at the texture coordinate 0, at its foot.
fn tanks(level: &PlacedLevel) -> Vec<(DVec3, f64, u8)> {
    let model = &level.model;
    model
        .sweeps
        .iter()
        .filter(|s| s.rings[0].along == 0.0)
        .map(|s| (model.origin + s.rings[0].anchor.as_dvec3(), f64::from(s.rings[0].half[0]), model.templates[s.template as usize].vertices[0].material))
        .collect()
}

fn degrees(ecef: DVec3) -> (f64, f64) {
    let g = geodesy::from_ecef(ecef);
    (g.lat.to_degrees(), g.lon.to_degrees())
}

/// The map's tanks in the box, each the mean of its outline's nodes and
/// its area by the shoelace in metres about that mean.
fn mapped_tanks() -> Vec<(f64, f64, f64, Vec<(f64, f64)>)> {
    let map = json("assets/landmarks/richmond_refinery_map.osm.json");
    let nodes: std::collections::HashMap<i64, (f64, f64)> =
        map["nodes"].as_array().unwrap().iter().map(|n| (n["id"].as_i64().unwrap(), (n["lat"].as_f64().unwrap(), n["lon"].as_f64().unwrap()))).collect();
    let mut tanks = Vec::new();
    for way in map["ways"].as_array().unwrap() {
        if way["tags"]["man_made"] != "storage_tank" {
            continue;
        }
        let ring: Vec<(f64, f64)> = way["nodes"].as_array().unwrap().iter().map(|id| nodes[&id.as_i64().unwrap()]).collect();
        let ring = &ring[..ring.len() - 1];
        let (lat, lon) = ring.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
        let (lat, lon) = (lat / ring.len() as f64, lon / ring.len() as f64);
        if !(BOUNDS[0]..=BOUNDS[2]).contains(&lat) || !(BOUNDS[1]..=BOUNDS[3]).contains(&lon) {
            continue;
        }
        let m = |p: &(f64, f64)| ((p.1 - lon) * 111_320.0 * lat.to_radians().cos(), (p.0 - lat) * 110_950.0);
        let area = (0..ring.len()).map(|k| {
            let (a, b) = (m(&ring[k]), m(&ring[(k + 1) % ring.len()]));
            a.0 * b.1 - b.0 * a.1
        }).sum::<f64>().abs() / 2.0;
        tanks.push((lat, lon, area, ring.to_vec()));
    }
    tanks
}

#[test]
fn every_mapped_tank_is_drawn_where_and_as_wide_as_mapped() {
    let mapped = mapped_tanks();
    assert!(mapped.len() > 100, "the map has {} tanks at the site", mapped.len());
    let mapped_area: f64 = mapped.iter().map(|t| t.2).sum();
    let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for (lat, lon) in mapped.iter().flat_map(|t| t.3.iter().copied()) {
        lo = (lo.0.min(lat), lo.1.min(lon));
        hi = (hi.0.max(lat), hi.1.max(lon));
    }
    for (n, level) in levels("Richmond refinery tanks").iter().enumerate() {
        let drawn: Vec<(DVec3, (), f64)> = tanks(level).into_iter().map(|t| (t.0, (), t.1)).collect();
        let finishes: std::collections::BTreeSet<u8> = tanks(level).iter().map(|t| t.2).collect();
        assert!(finishes.len() >= 4, "level {n}: the shells have the finishes {finishes:?}");
        // A floating roof, the dark finish 59, is in a wide tank
        // (FLOATING_WIDTH in landmark/refinery).
        let floating = level.model.sweeps.iter().filter(|s| level.model.templates[s.template as usize].vertices[0].material == 59).collect::<Vec<_>>();
        assert!(!floating.is_empty(), "level {n}: no floating roof");
        assert!(floating.iter().all(|s| s.rings[0].half[0] >= 14.0), "level {n}: a narrow tank with a floating roof");
        assert_eq!(drawn.len(), mapped.len(), "level {n}: tanks drawn and mapped");
        let area: f64 = drawn.iter().map(|c| std::f64::consts::PI * c.2 * c.2).sum();
        assert!((area / mapped_area - 1.0).abs() < 0.02, "level {n}: {area:.0} m² of tank roofs drawn, {mapped_area:.0} m² mapped");
        // The drawn site's edges, each tank's middle and radius, within 5 m of the map's.
        let (mut dlo, mut dhi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for (foot, _, r) in &drawn {
            let (lat, lon) = degrees(*foot);
            let (dlat, dlon) = (r / 110_950.0, r / (111_320.0 * lat.to_radians().cos()));
            dlo = (dlo.0.min(lat - dlat), dlo.1.min(lon - dlon));
            dhi = (dhi.0.max(lat + dlat), dhi.1.max(lon + dlon));
        }
        for (d, m, scale) in [(dlo.0, lo.0, 110_950.0), (dhi.0, hi.0, 110_950.0), (dlo.1, lo.1, 87_800.0), (dhi.1, hi.1, 87_800.0)] {
            assert!(((d - m) * scale).abs() < 5.0, "level {n}: an edge of the drawn site is {:.1} m from the map's", (d - m) * scale);
        }
        // Each mapped tank has a drawn one at its middle.
        for (lat, lon, area, _) in &mapped {
            let at = geodesy::to_ecef(geodesy::Geodetic::from_degrees(*lat, *lon, 0.0));
            let near = drawn.iter().map(|c| {
                let g = geodesy::from_ecef(c.0);
                (geodesy::to_ecef(geodesy::Geodetic { height: 0.0, ..g }).distance(at), c.2)
            }).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            let r = (area / std::f64::consts::PI).sqrt();
            assert!(near.0 < 0.1 * r + 1.0 && (near.1 / r - 1.0).abs() < 0.05, "the tank at {lat}, {lon}: drawn {near:?}, mapped radius {r:.1} m");
        }
    }
    let ownership = json("assets/landmarks/richmond_refinery.ownership.json");
    assert_eq!(ownership["osm_ways"].as_array().unwrap().len(), mapped.len() + 1, "every tank and the pier");
}

#[test]
fn the_tallest_stack_is_as_tall_as_the_faa_lists_it() {
    // The FAA's tallest structure at the site, read from its file here:
    // columns 84-88 are the height above the ground, ft.
    let text: String = fs::read(env::var("DOF").unwrap()).unwrap().iter().map(|&b| b as char).collect();
    let line = text.lines().find(|l| l.starts_with("06-001727")).expect("06-001727 in the file");
    let published = line[83..88].trim().parse::<f64>().unwrap() * FOOT;
    assert!((published - 275.0 * FOOT).abs() < 0.01, "the file gives {published} m");
    let survey = json("assets/landmarks/richmond_refinery.survey.json");
    let stacks = survey["stacks"].as_array().unwrap();
    let ground = stacks.iter().find(|s| s["obstacle"] == "06-001727").unwrap()["ground"].as_f64().unwrap();
    for level in levels("Richmond refinery stacks") {
        let drawn = copies(&level);
        assert_eq!(drawn.len(), stacks.len());
        let top = drawn.iter().map(|c| geodesy::from_ecef(c.1).height).fold(f64::MIN, f64::max);
        assert!((top - ground - published).abs() < 0.5, "the tallest stack stands {:.2} m, the FAA lists {published:.2} m", top - ground);
    }
}

#[test]
fn stacks_carry_red_obstruction_lights_and_the_site_has_lamps() {
    let set: Set = serde_json::from_slice(&fs::read("assets/landmarks/richmond_refinery.lights.json").unwrap()).unwrap();
    let red = set.lights.iter().filter(|l| matches!(l.fixture, Fixture::L810 | Fixture::L810Flashing | Fixture::L864)).count();
    let lamps = set.lights.iter().filter(|l| matches!(l.fixture, Fixture::ZonalRoadway { .. })).count();
    let survey = json("assets/landmarks/richmond_refinery.survey.json");
    let stacks = survey["stacks"].as_array().unwrap().len();
    assert!(red >= stacks - 1, "{red} red lights on {stacks} stacks");
    assert!((100..1500).contains(&lamps), "{lamps} lamps");
    // The wharf's lamps are its own, and light its deck.
    let wharf = index().landmarks.into_iter().find(|e| e.name == "Richmond refinery wharf").unwrap();
    let file = wharf.lights.expect("the wharf has lamps");
    let on_deck: Set = serde_json::from_slice(&fs::read(&file.path).unwrap()).unwrap();
    assert!((3..=96).contains(&on_deck.lights.len()) && on_deck.lights.iter().all(|l| !l.ground), "{} lamps on the wharf", on_deck.lights.len());
    // The one stack the FAA lists as lit has the region's lights on its crown.
    let obstacles: Set = serde_json::from_slice(&fs::read("assets/landmarks/obstacles.lights.json").unwrap()).unwrap();
    let crown = survey["stacks"].as_array().unwrap().iter().find(|s| s["obstacle"] == "06-002155").unwrap();
    let top = geodesy::to_ecef(geodesy::Geodetic::from_degrees(crown["lat"].as_f64().unwrap(), crown["lon"].as_f64().unwrap(), crown["ground"].as_f64().unwrap() + crown["height"].as_f64().unwrap()));
    let on = obstacles.lights.iter().filter(|l| l.what.contains("06-002155")).collect::<Vec<_>>();
    assert!(!on.is_empty() && on.iter().all(|l| !l.ground));
    assert!(on.iter().any(|l| DVec3::from_array(l.at).distance(top) < 0.5), "the FAA's light is on the drawn crown");
}
