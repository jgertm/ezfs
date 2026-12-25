//! A tree's crown for the nearest trees: its finest shape cut into sixteen
//! times as many triangles, with bumps from the noise. A crown of a few flat
//! sides alone looks like a boulder there.
//!
//! The shader raises the bumps as the crown grows in the picture, from none
//! at `gpu::NEAR_PLANT` pixels across (landmark.wgsl, `grown`). There, the
//! shape is the finest's to the pixel, and the change of shape does not show.
//! What the shader raises is in the fields that a plain vertex has its
//! cross-section in:
//!
//! | `reach_right` | How far the vertex moves, whole. |
//! | `reach_up` | The normal of the bumpy crown. |
//! | `place[0]` | What the leaves' colour is multiplied by. |
//! | `texture[1]` | 1, which marks such a vertex. |

use crate::landmark::Vertex;
use glam::Vec3;
use std::collections::HashMap;

/// How far the bumps reach out and in, of the crown's radius. ESTIMATE.
const BUMPS: [f32; 2] = [0.30, 0.17];
/// How many cells of the noise a crown's radius spans, for each of them.
const CELLS: [f64; 2] = [1.3, 2.9];
/// How much lighter the leaves are for each radius that they stand out:
/// a hollow has the shade of what is round it. ESTIMATE.
const SHADED: f32 = 1.6;
/// How much the leaves' own colour varies. ESTIMATE.
const MOTTLED: f32 = 0.16;
/// How high a crown is for each metre of its radius, about: what the bumps
/// are as round as.
const TALL: f32 = 2.0;

/// The bumpy crown of the triangles `crown` of a tree's finest shape. None
/// where the crown is not an even one: fronds and blades have a shape already.
pub fn near(vertices: &[Vertex], crown: &[u32]) -> Option<(Vec<Vertex>, Vec<u32>)> {
    let out = |v: &Vertex| v.place[0].hypot(v.place[1]);
    if crown.is_empty() || crown.iter().any(|&i| (0.01..0.99).contains(&out(&vertices[i as usize]))) {
        return None;
    }
    // Each corner once, though the faces round it name it apart.
    let mut corners: Vec<Vertex> = Vec::new();
    let mut held: HashMap<[u32; 3], u32> = HashMap::new();
    let mut hold = |vertex: Vertex, corners: &mut Vec<Vertex>| {
        *held.entry(vertex.position.map(f32::to_bits)).or_insert_with(|| {
            corners.push(vertex);
            corners.len() as u32 - 1
        })
    };
    let mut triangles: Vec<[u32; 3]> = crown.chunks_exact(3).map(|t| [0, 1, 2].map(|n| hold(vertices[t[n] as usize], &mut corners))).collect();
    for _ in 0..2 {
        triangles = triangles
            .into_iter()
            .flat_map(|[a, b, c]| {
                let mut between = |a: u32, b: u32| {
                    let middle = halfway(&corners[a.min(b) as usize], &corners[a.max(b) as usize]);
                    hold(middle, &mut corners)
                };
                let (ab, bc, ca) = (between(a, b), between(b, c), between(c, a));
                [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]
            })
            .collect();
    }
    let round = Vec3::new(1.0, 1.0, TALL);
    let plain: Vec<Vec3> = corners.iter().map(|v| Vec3::from(v.position) * round).collect();
    // A model's normal is stretched by a tree's scale the other way.
    let facing: Vec<Vec3> = corners.iter().map(|v| (Vec3::from_array([0, 1, 2].map(|n| f32::from(v.normal_light[n]))) / round).normalize_or_zero()).collect();
    let noise = |at: Vec3, cells: f64, seed: f64| noise::gradient(noise::VEGETATION.key(), noise::Point::new([f64::from(at.x) * cells + seed, f64::from(at.y) * cells, f64::from(at.z) * cells])) as f32;
    let bumps: Vec<f32> = plain.iter().map(|&at| BUMPS[0] * noise(at, CELLS[0], 0.5) + BUMPS[1] * noise(at, CELLS[1], 40.5)).collect();
    let bumpy: Vec<Vec3> = plain.iter().zip(&facing).zip(&bumps).map(|((&at, &way), &bump)| at + bump * way).collect();
    let (even, uneven) = (normals(&plain, &triangles), normals(&bumpy, &triangles));
    for (n, vertex) in corners.iter_mut().enumerate() {
        let normal = ((facing[n] + uneven[n] - even[n]).normalize_or_zero() * round).normalize_or_zero();
        let tint = 1.0 + SHADED * bumps[n] + MOTTLED * noise(plain[n], CELLS[1], 90.5);
        *vertex = Vertex { reach_right: (bumps[n] * facing[n] / round).to_array(), reach_up: normal.to_array(), place: [tint.clamp(0.4, 1.6), 0.0, vertex.place[2]], texture: [0.0, 1.0], ..*vertex };
    }
    Some((corners, triangles.into_iter().flatten().collect()))
}

/// The middle of an edge, as the triangle's own shading has it there.
fn halfway(a: &Vertex, b: &Vertex) -> Vertex {
    let mean = |n: usize| (f32::from(a.normal_light[n]) + f32::from(b.normal_light[n])) / 2.0;
    Vertex { position: (Vec3::from(a.position).midpoint(Vec3::from(b.position))).to_array(), normal_light: [0, 1, 2, 3].map(|n| mean(n).round() as i8), ..*a }
}

/// The normal at each corner, the mean of its faces' by their areas.
fn normals(at: &[Vec3], triangles: &[[u32; 3]]) -> Vec<Vec3> {
    let mut out = vec![Vec3::ZERO; at.len()];
    for t in triangles {
        let [a, b, c] = t.map(|i| at[i as usize]);
        let face = (b - a).cross(c - a);
        t.iter().for_each(|&i| out[i as usize] += face);
    }
    out.into_iter().map(Vec3::normalize_or_zero).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A crown of two cones base to base, on `sides` sides.
    fn crown(place: impl Fn(usize) -> f32) -> (Vec<Vertex>, Vec<u32>) {
        let corner = |x: f32, y: f32, z: f32, out: f32| Vertex::new([x, y, z], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [out * x, out * y, 0.5], [x, y, 2.0 * z - 1.0], 1.0, [0.0; 2], 84);
        let mut vertices: Vec<Vertex> = (0..8)
            .map(|k| {
                let (y, x) = (std::f32::consts::TAU * k as f32 / 8.0).sin_cos();
                corner(place(k) * x, place(k) * y, 0.5, 1.0)
            })
            .collect();
        vertices.extend([corner(0.0, 0.0, 0.0, 0.0), corner(0.0, 0.0, 1.0, 0.0)]);
        (vertices, (0..8u32).flat_map(|k| [k, (k + 1) % 8, 9, (k + 1) % 8, k, 8]).collect())
    }

    /// With no bump raised, it is the plain crown: each corner is on a face
    /// of it. The faces close, look out, and none turns over with all raised.
    #[test]
    fn the_bumps_start_from_the_plain_crown() {
        let (vertices, indices) = crown(|_| 1.0);
        let (near, triangles) = near(&vertices, &indices).unwrap();
        assert_eq!(triangles.len(), 16 * indices.len());
        let area = |at: &dyn Fn(u32) -> Vec3, t: &[u32]| (at(t[1]) - at(t[0])).cross(at(t[2]) - at(t[0]));
        let volume = |at: &dyn Fn(u32) -> Vec3, indices: &[u32]| indices.chunks(3).map(|t| at(t[0]).dot(at(t[1]).cross(at(t[2]))) / 6.0).sum::<f32>();
        let plain = |i: u32| Vec3::from(near[i as usize].position);
        let raised = |i: u32| plain(i) + Vec3::from(near[i as usize].reach_right);
        let whole = volume(&|i| Vec3::from(vertices[i as usize].position), &indices);
        assert!((volume(&plain, &triangles) / whole - 1.0).abs() < 1e-4);
        let share = volume(&raised, &triangles) / whole;
        println!("the bumpy crown holds {share:.2} of the plain one");
        assert!((0.8..1.25).contains(&share), "{share}");
        for t in triangles.chunks(3) {
            assert!(area(&plain, t).dot(area(&raised, t)) > 0.0, "a face turns over");
        }
        let tints = near.iter().map(|v| v.place[0]).sum::<f32>() / near.len() as f32;
        assert!((0.9..1.1).contains(&tints), "the leaves are {tints} times as light");
    }

    /// Fronds keep their own shape.
    #[test]
    fn fronds_have_no_bumps() {
        let (vertices, indices) = crown(|k| if k % 2 == 0 { 1.0 } else { 0.5 });
        assert!(near(&vertices, &indices).is_none());
    }
}
