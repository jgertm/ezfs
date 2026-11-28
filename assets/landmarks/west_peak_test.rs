//! The exterior seen on the ridge, at every delivered level.
use landmark::{
    index::Index,
    mesh::{Model, material},
    plan::Plan,
};
use std::fs;

#[test]
fn mapped_shell_matches_the_published_size_class() {
    let index =
        Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let dome = index
        .landmarks
        .iter()
        .find(|e| e.name == "Mount Tamalpais West Peak")
        .unwrap();
    let plan = Plan::at(geodesy::from_ecef(dome.centre.into()));
    // Exterior diameter of an S57-73 shell from Canada W8485-226456/A,
    // Annex B. The map's roof outline has metre-scale digitising uncertainty.
    let published = 56.5 * 0.3048;
    for level in &dome.levels {
        let mesh = Model::decode(&fs::read(&level.path).unwrap())
            .unwrap()
            .mesh();
        let points = mesh
            .vertices
            .iter()
            .filter(|v| v.material == material::AVIATION_WHITE)
            .map(|v| plan.of(mesh.origin + v.position.as_dvec3()));
        let (lo, hi) = points
            .map(|p| p.x)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
                (lo.min(x), hi.max(x))
            });
        assert!(
            (hi - lo - published).abs() < 2.,
            "shell diameter {}",
            hi - lo
        );
    }
}
