//! Compare a delivered model with the lidar returns that its survey kept.
use glam::DVec3;
use landmark::{index::Index, mesh::Mesh, mesh::Model, plan::Plan};
use serde_json::Value;
use std::fs;

pub struct Site {
    pub plan: Plan,
    /// Plan coordinates of the origin at ground height.
    pub ground: DVec3,
    /// Each level, finest first.
    pub levels: Vec<Mesh>,
    returns: Vec<DVec3>,
}

pub fn read(id: &str) -> Site {
    let data = |kind: &str| -> Value { serde_json::from_slice(&fs::read(format!("assets/landmarks/{id}.{kind}.json")).unwrap()).unwrap() };
    let survey = data("survey");
    let plan: Plan = serde_json::from_value(survey["plan"].clone()).unwrap();
    let ground = DVec3::Z * survey["origin"][2].as_f64().unwrap();
    // The regional building model excludes each way that the model replaces.
    let owned = data("ownership");
    for way in survey["osm_ways"].as_array().unwrap() {
        assert!(owned["osm_ways"].as_array().unwrap().contains(way));
    }
    let index = Index::from_json(&fs::read_to_string("assets/landmarks/landmarks.json").unwrap()).unwrap();
    let entry = index.landmarks.iter().find(|e| e.name == survey["name"].as_str().unwrap()).unwrap();
    let levels: Vec<_> = entry.levels.iter().map(|l| Model::decode(&fs::read(&l.path).unwrap()).unwrap().mesh()).collect();
    for (level, mesh) in entry.levels.iter().zip(&levels) {
        assert_eq!(mesh.indices.len() as u64 / 3, level.triangles);
        eprintln!("{} m level: {} triangles, {} bytes", level.tolerance, level.triangles, level.bytes);
    }
    // The far level is cheap, by itself or beside the nearest one.
    let far = entry.levels.last().unwrap().triangles;
    assert!(far < 1000 || far * 5 < entry.levels[0].triangles);
    let returns: Vec<[f64; 3]> = serde_json::from_value(survey["returns"].clone()).unwrap();
    let returns = returns.into_iter().map(|p| DVec3::from_array(p) * 0.01 + ground).collect();
    Site { plan, ground, levels, returns }
}

impl Site {
    /// Distances from the model to the survey at two shares of the returns.
    /// Use one in `every` of the returns at least `above` the ground, m.
    pub fn misses(&self, level: usize, every: usize, above: f64, shares: [f64; 2]) -> [f64; 2] {
        let mesh = &self.levels[level];
        let corner = |i: &u32| self.plan.of(mesh.origin + mesh.vertices[*i as usize].position.as_dvec3());
        let triangles: Vec<_> = mesh.indices.chunks_exact(3).map(|t| [corner(&t[0]), corner(&t[1]), corner(&t[2])]).collect();
        let high = self.returns.iter().filter(|p| p.z > self.ground.z + above);
        let mut misses: Vec<_> = high.step_by(every).map(|&p| triangles.iter().map(|t| distance(p, t)).fold(f64::INFINITY, f64::min)).collect();
        assert!(misses.len() > 200, "only {} returns", misses.len());
        misses.sort_by(f64::total_cmp);
        shares.map(|s| misses[(misses.len() as f64 * s) as usize])
    }
}

/// From a point to the nearest point of a triangle.
fn distance(p: DVec3, [a, b, c]: &[DVec3; 3]) -> f64 {
    let normal = (b - a).cross(c - a);
    let edges = [(*a, *b), (*b, *c), (*c, *a)];
    if normal.length_squared() > 1e-12 && edges.iter().all(|(s, e)| (e - s).cross(p - s).dot(normal) >= 0.) {
        return (p - a).dot(normal.normalize()).abs();
    }
    edges
        .iter()
        .map(|(s, e)| {
            let d = e - s;
            let t = if d.length_squared() > 0. { ((p - s).dot(d) / d.length_squared()).clamp(0., 1.) } else { 0. };
            p.distance(s + d * t)
        })
        .fold(f64::INFINITY, f64::min)
}
