//! The delivered pyramid against the surveyed station and architectural heights.
use geodesy::Geodetic;
use landmark::{
    index::Index,
    mesh::{Model, material},
    plan::Plan,
};
use std::fs;

#[test]
fn spire_and_both_wings_stand_above_the_four_sided_facade() {
    let read = |file| fs::read_to_string(file).unwrap();
    let index = Index::from_json(&read("assets/landmarks/landmarks.json")).unwrap();
    let entry = index
        .landmarks
        .iter()
        .find(|e| e.name == "Transamerica Pyramid")
        .unwrap();
    // USGS NSMP structural station 1239. The published position is rounded
    // to 0.0001 degree, about 7 m to the farthest corner of its rounding cell.
    // https://earthquake.usgs.gov/monitoring/nsmp/arrays/
    let station = Plan::at(Geodetic::from_degrees(37.7952, -122.4028, 0.));
    let set = lights::Set::from_json(&read("assets/landmarks/obstacles.lights.json")).unwrap();
    let beacon = set
        .lights
        .iter()
        .filter(|l| l.what.contains("06-000928"))
        .map(|l| {
            assert!(matches!(l.fixture, lights::Fixture::L864));
            assert!(!l.ground);
            station.of(l.at.into())
        })
        .max_by(|a, b| a.z.total_cmp(&b.z))
        .unwrap();
    assert!(beacon.truncate().length() < 7.2, "USGS to cap {beacon:?}");
    for level in &entry.levels {
        let mesh = Model::decode(&fs::read(&level.path).unwrap())
            .unwrap()
            .mesh();
        let pts: Vec<_> = mesh
            .vertices
            .iter()
            .map(|v| (station.of(mesh.origin + v.position.as_dvec3()), v.material))
            .collect();
        let ground = pts.iter().map(|(p, _)| p.z).fold(f64::INFINITY, f64::min);
        let top = pts
            .iter()
            .map(|(p, _)| p.z)
            .fold(f64::NEG_INFINITY, f64::max);
        let lit = pts
            .iter()
            .filter(|(_, m)| *m == material::LIT_ALUMINIUM)
            .map(|(p, _)| p.z)
            .fold(f64::INFINITY, f64::min);
        // CTBUH: 260 m architectural and 195 m occupied height, to the nearest
        // metre. The cloud measures street grade and the top of the cap.
        // https://www.skyscrapercenter.com/building/transamerica-pyramid/772
        assert!((top - ground - 260.).abs() < 1., "height {}", top - ground);
        assert!(
            (lit - ground - 195.).abs() < 1.,
            "spire base {}",
            lit - ground
        );
        assert!(
            (top - beacon.z).abs() < 0.02,
            "beacon above cap {}",
            beacon.z - top
        );
        // Both opaque shaft roofs project east and west of the lit spire.
        let roofs: Vec<_> = pts
            .iter()
            .filter(|(p, m)| *m == material::WHITE_QUARTZ && p.z > lit + 1.)
            .map(|(p, _)| p.x - beacon.x)
            .collect();
        assert!(
            roofs.iter().any(|&x| x < -10.) && roofs.iter().any(|&x| x > 10.),
            "missing projecting shaft"
        );
    }
}
