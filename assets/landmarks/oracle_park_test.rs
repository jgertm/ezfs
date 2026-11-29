//! The Giants' venue inventory, outfield distances and five floodlight standards.
//! https://statsapi.mlb.com/api/v1/venues/2395?hydrate=location,fieldInfo
//! https://www.mlb.com/giants/ballpark/information/guide
use glam::DVec2;
use landmark::{
    index::Index,
    mesh::{Model, material},
    plan::Plan,
};
use std::fs;

fn crossing(from: DVec2, bearing: f64, chain: &[DVec2]) -> f64 {
    let a = bearing.to_radians();
    let ray = DVec2::new(a.sin(), a.cos());
    chain
        .windows(2)
        .filter_map(|pair| {
            let (q, e) = (pair[0] - from, pair[1] - pair[0]);
            let d = ray.perp_dot(e);
            let (r, u) = (q.perp_dot(e) / d, q.perp_dot(ray) / d);
            (r > 0. && (0.0..=1.).contains(&u)).then_some(r)
        })
        .min_by(f64::total_cmp)
        .unwrap()
}

#[test]
fn waterfront_ballpark_matches_the_giants_inventory() {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let entry = index
        .landmarks
        .iter()
        .find(|e| e.name == "Oracle Park")
        .unwrap();
    let s: serde_json::Value =
        serde_json::from_slice(&fs::read("assets/landmarks/oracle_park.survey.json").unwrap())
            .unwrap();
    let plan: Plan = serde_json::from_value(s["plan"].clone()).unwrap();
    let team = geodesy::Geodetic::from_degrees(37.778383, -122.389448, 0.);
    assert!(plan.of(geodesy::to_ecef(team)).truncate().length() < 25.);
    let mound: Vec<DVec2> = serde_json::from_value(s["infield"][2].clone()).unwrap();
    let theta = 85f64.to_radians(); // MLB's venue azimuth, clockwise from north.
    // The pitching plate is 60 ft 6 in from home. The mapped mound centre
    // and the rubber can differ by 18 inches (Official Baseball Rules 2.01).
    let home = mound.iter().sum::<DVec2>() / mound.len() as f64
        - DVec2::new(theta.sin(), theta.cos()) * (60.5 * 0.3048);
    let mut opening: Vec<DVec2> = serde_json::from_value(s["opening"].clone()).unwrap();
    opening.push(opening[0]);
    let fence: Vec<DVec2> = serde_json::from_value(s["fence"].clone()).unwrap();
    let mut measurements = Vec::new();
    for (angle, feet, wall) in [
        (40., 339., &opening),
        (85., 391., &fence),
        (130., 309., &opening),
    ] {
        let metres = crossing(home, angle, wall);
        measurements.push(metres);
        // The volunteer outlines are from imagery, and the mound replaces
        // the rubber. Two metres covers both their placement and that offset.
        assert!(
            (metres - feet * 0.3048).abs() < 2.,
            "{angle} degrees: {metres} m"
        );
    }
    assert_eq!(s["banks"].as_array().unwrap().len(), 5);
    let mesh = Model::decode(&fs::read(&entry.levels[0].path).unwrap())
        .unwrap()
        .mesh();
    // The three infield decks share their rear rail along both foul lines
    // and around home plate. Test the actual mesh; isolated peaks do not
    // give a green rim in each of these three quadrants.
    let grandstand = s["stands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "grandstand")
        .unwrap();
    let bands = grandstand["bands"].as_array().unwrap();
    let seats: Vec<_> = bands.iter().filter(|b| b["kind"] == "seats").collect();
    assert_eq!(seats.len(), 3);
    for tier in seats {
        let rim = tier["back"][1].as_f64().unwrap();
        let mut quadrants = std::collections::BTreeSet::new();
        for v in mesh
            .vertices
            .iter()
            .filter(|v| v.material == material::GREEN_SEATING)
        {
            let p = plan.of(mesh.origin + v.position.as_dvec3());
            if (p.z - rim).abs() < 0.06 {
                quadrants.insert((p.x >= 0., p.y >= 0.));
            }
        }
        assert!(
            quadrants.len() >= 3,
            "shared green rim at {rim:.2} m reaches {quadrants:?}"
        );
    }
    let roof = bands.iter().find(|b| b["kind"] == "roof").unwrap();
    assert_eq!(roof["front"][1], roof["back"][1]);
    assert!(mesh.vertices.iter().any(|v| {
        v.material == material::ROOFING
            && (plan.of(mesh.origin + v.position.as_dvec3()).z - roof["front"][1].as_f64().unwrap())
                .abs()
                < 0.06
    }));
    assert_eq!(s["screens"].as_array().unwrap().len(), 1);
    let drawn_floor = s["field_plane"].as_f64().unwrap();
    for corner in &mound {
        assert!(
            mesh.vertices
                .iter()
                .filter(|v| v.material == material::TERRACOTTA)
                .any(|v| {
                    plan.of(mesh.origin + v.position.as_dvec3())
                        .distance(corner.extend(drawn_floor))
                        < 0.05
                }),
            "missing surveyed mound at {corner:?}"
        );
    }
    let tallest = mesh
        .vertices
        .iter()
        .filter(|v| v.material == material::GALVANIZED_STEEL)
        .map(|v| plan.of(mesh.origin + v.position.as_dvec3()).z)
        .fold(f64::NEG_INFINITY, f64::max)
        - s["floor"].as_f64().unwrap();
    eprintln!("foul lines and centre {measurements:?} m, tallest light bank {tallest:.2} m");
    // The operator gives no base datum for 178 ft. The measured turf is
    // our common reference for all five standards around the ballpark.
    assert!((tallest - 178. * 0.3048).abs() < 3.);
}
