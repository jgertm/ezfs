//! Independent architectural dimensions and the meshes actually shipped to the page.
use glam::DVec2;
use landmark::{
    index::Index,
    mesh::{PlacedLevel, material},
    plan::Plan,
};
use serde_json::Value;
use std::fs;
fn data(name: &str) -> Value {
    serde_json::from_slice(&fs::read(format!("assets/landmarks/{name}")).unwrap()).unwrap()
}
fn delivered(id: &str, finish: u8) -> Value {
    let s = data(&format!("{id}.survey.json"));
    let owned = data(&format!("{id}.ownership.json"));
    for way in s["osm_ways"].as_array().unwrap() {
        assert!(owned["osm_ways"].as_array().unwrap().contains(way));
    }
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let entry = index
        .landmarks
        .iter()
        .find(|e| s["name"] == e.name)
        .unwrap();
    assert!(entry.thickness > 0.);
    for (i, level) in entry.levels.iter().enumerate() {
        let mesh = PlacedLevel::decode(&fs::read(&level.path).unwrap())
            .unwrap()
            .model
            .mesh();
        assert_eq!(mesh.indices.len() as u64 / 3, level.triangles);
        if i == 0 {
            assert!(mesh.vertices.iter().any(|v| v.material == finish));
        }
    }
    s
}
#[test]
fn reflector() {
    let s = delivered("dish", material::PAINTED_METAL);
    // SRI, “The Dish and its long history”, describes the 150-foot reflector.
    // The envelope of 48 rim sectors is sampled at 0.45 m on each side.
    let d = s["measurements"][0]["diameter"].as_f64().unwrap();
    assert!((d - 150. * 0.3048).abs() < 0.9, "diameter {d}");
    // The lidar rim is centred over the independently mapped mount.
    assert!(s["measurements"][0]["rim_offset"].as_f64().unwrap() < d / 4.);
    assert!(s["measurements"][0]["sag"].as_f64().unwrap() > 0.);
}
