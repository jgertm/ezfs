//! Santa Clara County stadium inventory, object 1861, and NFL Rule 1, section 1.
//! https://maps.santaclaracounty.gov/server/rest/services/basic/SCCPointOfInterest/MapServer/22
//! https://operations.nfl.com/the-rules/nfl-rulebook/
use glam::DVec2;
use landmark::{
    index::Index,
    mesh::{Model, material},
    plan::Plan,
};
use std::fs;

#[test]
fn the_county_stadium_has_a_regulation_football_field() {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let entry = index
        .landmarks
        .iter()
        .find(|e| e.name == "Levi’s Stadium")
        .unwrap();
    let s: serde_json::Value =
        serde_json::from_slice(&fs::read("assets/landmarks/levis_stadium.survey.json").unwrap())
            .unwrap();
    let plan: Plan = serde_json::from_value(s["plan"].clone()).unwrap();
    let county = geodesy::Geodetic::from_degrees(37.40294082, -121.96978464, 0.);
    // The county's venue point lies on the field, south of midfield.
    assert!(plan.of(geodesy::to_ecef(county)).truncate().length() < 30.);
    let floor = s["field_plane"].as_f64().unwrap();
    let mesh = Model::decode(&fs::read(&entry.levels[0].path).unwrap())
        .unwrap()
        .mesh();
    // On the upper east sideline the rear edge runs either side of
    // midfield. A separate radial ridge for each section loses that line.
    let east = s["stands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "east")
        .unwrap();
    let tiers: Vec<_> = east["bands"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| b["kind"] == "seats")
        .collect();
    assert_eq!(tiers.len(), 4);
    let rim = tiers.last().unwrap()["back"][1].as_f64().unwrap();
    let mut north = false;
    let mut south = false;
    for v in mesh
        .vertices
        .iter()
        .filter(|v| v.material == material::RED_SEATING)
    {
        let p = plan.of(mesh.origin + v.position.as_dvec3());
        if (p.z - rim).abs() < 0.06 && p.x > 0. {
            north |= p.y > 0.;
            south |= p.y < 0.;
        }
    }
    assert!(
        north && south,
        "upper east seating rim does not cross midfield"
    );
    let mapped: Vec<DVec2> = serde_json::from_value(s["field"].clone()).unwrap();
    let short = (mapped[1] - mapped[0]).normalize();
    let long = short.perp();
    let mut along = Vec::new();
    let mut across = Vec::new();
    for v in &mesh.vertices {
        let p = plan.of(mesh.origin + v.position.as_dvec3());
        // Of the white perimeter and yard lines, omit the outer edge of
        // the six-foot surround. Its four corners coincide with the map.
        if v.material == material::AVIATION_WHITE
            && (p.z - floor).abs() < 0.03
            && mapped.iter().all(|q| q.distance(p.truncate()) > 0.1)
        {
            along.push(p.truncate().dot(long));
            across.push(p.truncate().dot(short));
        }
    }
    let range = |v: &[f64]| {
        v.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            - v.iter().copied().fold(f64::INFINITY, f64::min)
    };
    let (length, width) = (range(&along), range(&across));
    eprintln!("playing field {length:.2} by {width:.2} m");
    assert!((length - 360. * 0.3048).abs() < 0.6 && (width - 160. * 0.3048).abs() < 0.6);
    assert_eq!(s["screens"].as_array().unwrap().len(), 2);
    assert!(
        mesh.vertices
            .iter()
            .any(|v| v.material == material::UNLIT_GLAZING)
    );
    assert!(
        s["osm_relations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|id| id.as_i64() == Some(14507664))
    );
}

// Both stadium records in the pinned FAA Digital Obstacle File specify red
// lighting and 236 ft AGL. The regional lights feed the simulator at night.
#[test]
fn both_recorded_stadium_obstacles_have_their_red_beacons() {
    let regional: serde_json::Value =
        serde_json::from_slice(&fs::read("assets/landmarks/obstacles.lights.json").unwrap())
            .unwrap();
    for id in ["06-029232", "06-323794"] {
        let fixtures: Vec<_> = regional["lights"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["what"].as_str().unwrap().contains(id))
            .collect();
        assert_eq!(fixtures.len(), 2);
        assert!(fixtures.iter().any(|f| f["fixture"]["kind"] == "l864"
            && (f["mount"].as_f64().unwrap() - 236. * 0.3048).abs() < 0.01));
        assert!(
            fixtures
                .iter()
                .any(|f| f["fixture"]["kind"] == "l810_flashing")
        );
    }
}
