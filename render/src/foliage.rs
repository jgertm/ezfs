//! A tree's crown for the nearest trees: its finest shape cut into sixteen
//! times as many triangles, with bumps from the noise. A crown of a few flat
//! sides alone looks like a boulder there. A conifer's is cut into layers of
//! branches that droop, each of its own length.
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

use crate::landmark::{Leaves, Vertex};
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

/// The crown for the nearest trees of the triangles `crown` of a tree's finest
/// shape. None for fronds and blades, which have a shape already.
pub fn near(vertices: &[Vertex], crown: &[u32], leaves: Leaves) -> Option<(Vec<Vertex>, Vec<u32>)> {
    match leaves {
        Leaves::Lumps => Some(lumps(vertices, crown)),
        Leaves::Layers(layers) => Some(layered(vertices, crown, u32::from(layers))),
        Leaves::Fronds => None,
    }
}

/// How far the tips of a conifer's layer reach past its even crown, and how
/// far in it is between two layers, of the crown's radius there. ESTIMATES.
const TIPS: f32 = 1.16;
const BETWEEN: f32 = 0.60;
/// How far below its root a layer's tips hang, of the height of a layer.
const DROOP: f32 = 0.80;
/// How much the reach of the branches of one layer differs, and their height.
const RAGGED: [f32; 2] = [0.34, 0.45];

/// Layers of branches round the cone of `crown`: a ring of tips for each and
/// a ring where it goes in to the next. Two corners stand on each flat side
/// of the cone, so that the shape starts as the cone.
fn layered(vertices: &[Vertex], crown: &[u32], layers: u32) -> (Vec<Vertex>, Vec<u32>) {
    // The cone's rings, from the foot up: height, radius and light.
    let mut rings: Vec<(f32, f32, f32)> = Vec::new();
    for v in crown.iter().map(|&i| &vertices[i as usize]) {
        let [x, y, z] = v.position;
        if !rings.iter().any(|ring| ring.0 == z) {
            rings.push((z, x.hypot(y), f32::from(v.normal_light[3])));
        }
    }
    rings.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (foot, top) = (rings[0].0, rings[rings.len() - 1].0);
    let sides = crown.iter().filter(|&&i| vertices[i as usize].position[2] == foot).collect::<std::collections::HashSet<_>>().len() as u32;
    let at = |z: f32| {
        let pair = rings.windows(2).find(|pair| z <= pair[1].0).unwrap_or(&rings[rings.len() - 2..]);
        let t = ((z - pair[0].0) / (pair[1].0 - pair[0].0)).clamp(0.0, 1.0);
        (pair[0].1 + t * (pair[1].1 - pair[0].1), pair[0].2 + t * (pair[1].2 - pair[0].2))
    };
    let own = vertices[crown[0] as usize].normal_light.map(f32::from);
    let upright = own[2] / own[0].hypot(own[1]);
    let around = 2 * sides;
    let high = (top - foot) / (layers as f32 + 0.35);
    let noise = |k: u32, layer: u32, seed: f64| noise::value(noise::VEGETATION.key(), noise::Point::new([f64::from(k) * 1.37 + seed, f64::from(layer) * 7.31, 0.5])) as f32;
    let mut corners: Vec<Vertex> = Vec::new();
    // Where each corner goes, and what its leaves' colour is taken by.
    let (mut raised, mut tints) = (Vec::new(), Vec::new());
    let mut ring = |z: f32, reach: &dyn Fn(u32) -> (f32, f32, f32)| {
        for k in 0..around {
            let (y, x) = (std::f32::consts::TAU * k as f32 / around as f32).sin_cos();
            let (r, light) = at(z);
            // The middle of a flat side is nearer than its corners.
            let r = if k % 2 == 1 { r * (std::f32::consts::PI / sides as f32).cos() } else { r };
            let slope = [x, y, upright];
            let (out, up, tint) = reach(k);
            corners.push(Vertex { position: [r * x, r * y, z], place: [0.0, 0.0, 0.5], reach_right: [0.0; 3], reach_up: [0.0; 3], ..Vertex::new([0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], Vec3::from(slope).normalize().to_array(), light / 127.0, [0.0; 2], vertices[crown[0] as usize].material) });
            raised.push(Vec3::new(r * out * x, r * out * y, z + up * high));
            tints.push(tint);
        }
    };
    for layer in 0..layers {
        let tip = foot + high * layer as f32;
        ring(tip, &|k| {
            let own = noise(k, layer, 0.5);
            (TIPS + RAGGED[0] * own, RAGGED[1] * noise(k, layer, 50.5) - DROOP * 0.2, 1.22 + 0.3 * own)
        });
        ring(tip + DROOP * high, &|k| (BETWEEN + 0.1 * noise(k, layer, 90.5), 0.0, 0.55));
    }
    ring(top, &|_| (1.0, 0.0, 1.15));
    let rows = 2 * layers + 1;
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    for row in 0..rows - 1 {
        for a in 0..around {
            let b = (a + 1) % around;
            let (here, next) = (row * around, (row + 1) * around);
            triangles.push([here + a, here + b, next + b]);
            if row + 2 < rows {
                triangles.push([here + a, next + b, next + a]);
            }
        }
    }
    // As round as a crown twice as high as wide, so that the light of its
    // sides is not all from below or above.
    let round = Vec3::new(1.0, 1.0, TALL);
    // The leaves face up by as much more than the cone as the crown's own do.
    let upward = Vec3::new(1.0, 1.0, upright * (top - foot));
    let normals = normals(&raised.iter().map(|&p| p * round).collect::<Vec<_>>(), &triangles);
    for (n, vertex) in corners.iter_mut().enumerate() {
        let facing = Vec3::from_array([0, 1, 2].map(|i| f32::from(vertex.normal_light[i]) / 127.0));
        let normal = ((normals[n] * round * upward).normalize_or_zero() + facing).normalize_or_zero();
        *vertex = Vertex { reach_right: (raised[n] - Vec3::from(vertex.position)).to_array(), reach_up: normal.to_array(), place: [tints[n], 0.0, 0.5], texture: [0.0, 1.0], ..*vertex };
    }
    (corners, triangles.into_iter().flatten().collect())
}

/// Bumps on a round crown.
fn lumps(vertices: &[Vertex], crown: &[u32]) -> (Vec<Vertex>, Vec<u32>) {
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
    (corners, triangles.into_iter().flatten().collect())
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
        let (near, triangles) = lumps(&vertices, &indices);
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

    /// A conifer's layers start from its cone, close, and look out.
    #[test]
    fn the_layers_start_from_the_cone() {
        let corner = |x: f32, y: f32, z: f32| Vertex::new([x, y, z], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [x, y, 0.5], [x, y, 1.0], 1.0, [0.0; 2], 167);
        let ring = |z: f32, r: f32| (0..7).map(move |k| (std::f32::consts::TAU * k as f32 / 7.0).sin_cos()).map(move |(y, x)| corner(r * x, r * y, z));
        let vertices: Vec<Vertex> = ring(0.1, 1.0).chain(ring(1.0, 0.0)).collect();
        let indices: Vec<u32> = (0..7u32).flat_map(|k| [k, (k + 1) % 7, 7 + k]).collect();
        let (near, triangles) = near(&vertices, &indices, Leaves::Layers(9)).unwrap();
        println!("{} triangles, {} corners", triangles.len() / 3, near.len());
        let mut wide = 0.0f32;
        for v in &near {
            let [x, y, z] = v.position;
            let cone = (1.0 - z) / 0.9;
            assert!(x.hypot(y) <= cone + 1e-4 && x.hypot(y) >= 0.9 * cone - 1e-4, "{:?} is off the cone", v.position);
            let at = Vec3::from(v.position) + Vec3::from(v.reach_right);
            assert!((-0.02..=1.0001).contains(&at.z));
            wide = wide.max(at.truncate().length());
        }
        assert!((1.05..1.5).contains(&wide), "{wide}");
        // Every edge but those of the open foot is of two faces.
        let mut edges: HashMap<[u32; 2], i32> = HashMap::new();
        triangles.chunks(3).flat_map(|t| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]]).for_each(|[a, b]| *edges.entry([a.min(b), a.max(b)]).or_default() += if a < b { 1 } else { -1 });
        assert!(edges.iter().filter(|(_, n)| **n != 0).all(|([a, b], _)| (*a < 14 && *b < 14) || near[*b as usize].position[2] == 1.0));
    }
}
