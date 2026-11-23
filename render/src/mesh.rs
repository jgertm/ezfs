//! Triangle mesh for a set of cuboids.

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use crate::Cuboid;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
}

/// The two triangles of a unit quad, counter-clockwise.
const QUAD: [(f32, f32); 6] = [
    (-1.0, -1.0),
    (1.0, -1.0),
    (1.0, 1.0),
    (-1.0, -1.0),
    (1.0, 1.0),
    (-1.0, 1.0),
];

fn face(cuboid: &Cuboid, normal: Vec3) -> impl Iterator<Item = Vertex> {
    // Tangents chosen so that u x v = normal, which keeps the winding
    // counter-clockwise seen from outside.
    let u = Vec3::new(normal.z, normal.x, normal.y);
    let v = normal.cross(u);
    let cuboid = *cuboid;
    QUAD.into_iter().map(move |(a, b)| Vertex {
        position: (cuboid.center + cuboid.half * (normal + u * a + v * b)).to_array(),
        normal: normal.to_array(),
        color: cuboid.color.to_array(),
    })
}

pub fn mesh(cuboids: &[Cuboid]) -> Vec<Vertex> {
    const NORMALS: [Vec3; 6] = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];
    cuboids
        .iter()
        .flat_map(|c| NORMALS.into_iter().flat_map(move |n| face(c, n)))
        .collect()
}
