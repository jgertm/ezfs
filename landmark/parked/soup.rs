//! A playable aircraft's triangles as it stands on the ground, and which of
//! them can be seen from outside.

use std::collections::HashMap;

use glam::Vec3;
use landmark_format::occlusion::{Bvh, hemisphere};
use model::Model;

/// Triangles about a stand: x forward of the main wheels, y left, z up from
/// the ground.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub at: [Vec3; 3],
    /// Indices into `Soup::nodes` and `Soup::materials`.
    pub node: u16,
    pub material: u16,
    /// The connected surface that it is of, numbered over the aircraft.
    pub island: u32,
}

impl Face {
    /// Square to it, twice its area long.
    pub fn normal(&self) -> Vec3 {
        (self.at[1] - self.at[0]).cross(self.at[2] - self.at[0])
    }
}

pub struct Soup {
    pub faces: Vec<Face>,
    pub nodes: Vec<String>,
    pub materials: Vec<String>,
}

/// Corners nearer than this are one, m.
const WELD: f32 = 1e-4;

pub fn welded(p: Vec3) -> [i32; 3] {
    (p / WELD).round().as_ivec3().to_array()
}

/// The box about some places.
pub fn bounds(places: impl Iterator<Item = Vec3>) -> [Vec3; 2] {
    places.fold([Vec3::INFINITY, Vec3::NEG_INFINITY], |[low, high], p| [low.min(p), high.max(p)])
}

/// The model at rest: the wheels down, the flaps up, nothing armed.
pub fn read(model: &Model) -> Result<Soup, String> {
    let placed = model::rest(model);
    let record = &model.aircraft;
    let (sin, cos) = record.ground_pitch.sin_cos();
    let stood = |p: Vec3| Vec3::new(-(p.y * sin + p.z * cos), -p.x, record.height_above_ground(p));
    let mut faces = Vec::new();
    for (n, node) in model.nodes.iter().enumerate().filter(|(_, node)| node.armament.is_none()) {
        for p in node.mesh.iter().flat_map(|&mesh| &model.meshes[mesh].primitives) {
            faces.extend(p.indices.chunks_exact(3).map(|t| Face {
                at: [0, 1, 2].map(|k| stood(placed[n].transform_point3(p.positions[t[k] as usize]))),
                node: n as u16,
                material: p.material as u16,
                island: 0,
            }));
        }
    }
    let nodes: Vec<String> = model.nodes.iter().map(|n| n.name.clone()).collect();
    let wheels: Vec<f32> = nodes.iter().enumerate().filter(|(_, name)| name.starts_with("main_wheel_") && !name.contains("fairing")).map(|(n, _)| {
        let [low, high] = bounds(faces.iter().filter(|f| usize::from(f.node) == n).flat_map(|f| f.at));
        (low.x + high.x) / 2.0
    }).collect();
    if wheels.is_empty() {
        return Err(format!("{} has no main_wheel node", record.name));
    }
    let middle = wheels.iter().sum::<f32>() / wheels.len() as f32;
    for face in &mut faces {
        face.at = face.at.map(|p| p - Vec3::X * middle);
    }
    let mut soup = Soup { faces, nodes, materials: model.materials.iter().map(|m| m.name.clone()).collect() };
    soup.faces.retain(|f| f.normal().length() > 1e-9);
    soup.number();
    Ok(soup)
}

impl Soup {
    pub fn node(&self, face: &Face) -> &str {
        &self.nodes[usize::from(face.node)]
    }

    pub fn material(&self, face: &Face) -> &str {
        &self.materials[usize::from(face.material)]
    }

    /// Numbers the connected surfaces of each node.
    fn number(&mut self) {
        fn root(of: &mut [u32], mut n: u32) -> u32 {
            while of[n as usize] != n {
                of[n as usize] = of[of[n as usize] as usize];
                n = of[n as usize];
            }
            n
        }
        let mut corners: HashMap<(u16, [i32; 3]), u32> = HashMap::new();
        let mut of: Vec<u32> = Vec::new();
        for face in &mut self.faces {
            let ids = face.at.map(|p| *corners.entry((face.node, welded(p))).or_insert_with(|| {
                of.push(of.len() as u32);
                of.len() as u32 - 1
            }));
            let first = root(&mut of, ids[0]);
            for id in &ids[1..] {
                let other = root(&mut of, *id);
                of[other as usize] = first;
            }
            face.island = first;
        }
        for face in &mut self.faces {
            face.island = root(&mut of, face.island);
        }
    }

    /// Takes out what nobody sees from outside: a triangle none of whose
    /// places has a free line to the open on the side that it faces. The
    /// ground hides nothing: a camera can be as low as it.
    pub fn outside(&mut self) {
        let triangles: Vec<[Vec3; 3]> = self.faces.iter().map(|f| f.at).collect();
        let bvh = Bvh::new(&triangles);
        let directions = hemisphere();
        let seen = laps::parallel::map_range(self.faces.len(), |n| {
            let face = &self.faces[n];
            let normal = face.normal().normalize();
            let (x, y) = normal.any_orthonormal_pair();
            let [a, b, c] = face.at;
            let places = [[1.0, 1.0, 1.0], [8.0, 1.0, 1.0], [1.0, 8.0, 1.0], [1.0, 1.0, 8.0]].map(|w: [f32; 3]| (a * w[0] + b * w[1] + c * w[2]) / w.iter().sum::<f32>());
            places.iter().any(|&p| directions.iter().any(|d| {
                let ray = (x * d.x + y * d.y + normal * d.z).normalize();
                !bvh.hits(&triangles, p + normal * 1e-3, ray)
            }))
        });
        let mut seen = seen.into_iter();
        self.faces.retain(|_| seen.next() == Some(true));
    }
}
