//! What the build delivers of the landmarks, read by the tests that hold it
//! to the real world.
use glam::DVec3;
use landmark::{
    index::{Entry, Index, Level},
    mesh::{Mesh, PlacedLevel},
    plan::Plan,
};
use serde::de::DeserializeOwned;
use std::fs;

/// A JSON file of this package, by its name.
pub fn json<T: DeserializeOwned>(name: &str) -> T {
    let path = format!("assets/landmarks/{name}");
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// A landmark of the served list, by its name.
pub fn landmark(name: &str) -> Entry {
    let list = fs::read_to_string("assets/landmarks/landmarks.json").unwrap();
    let index = Index::from_json(&list).unwrap();
    let entry = index.landmarks.into_iter().find(|e| e.name == name);
    entry.unwrap_or_else(|| panic!("no landmark has the name {name}"))
}

/// The mesh of a level. Its placements are left out.
pub fn mesh(level: &Level) -> Mesh {
    PlacedLevel::decode(&fs::read(&level.path).unwrap()).unwrap().model.mesh()
}

/// Each vertex of a mesh in the coordinates of a plan.
pub fn points(mesh: &Mesh, plan: &Plan) -> impl Iterator<Item = DVec3> {
    mesh.vertices.iter().map(|v| plan.of(mesh.origin + v.position.as_dvec3()))
}
