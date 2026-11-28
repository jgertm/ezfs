//! Ambient occlusion, baked: how much of the sky each vertex of a
//! landmark sees past the landmark itself.
//!
//! The renderer lights a surface by the sky as if nothing stood between
//! them (`ambient`, render/shaders/common.wgsl). Under a deck, between
//! the rows of a hangar, in the corner of a girder's web and flange,
//! something does. A landmark does not move, so what it hides of the
//! sky from itself is worked out once, in the build, from its triangles,
//! and the page multiplies the sky's light by it
//! (`render/shaders/landmark.wgsl`).
//!
//! From each vertex, rays go out over the hemisphere its surface faces,
//! as many in each part of it as that part's share of the light a
//! surface takes from an even sky (the cosine law): `DIRECTIONS` rays
//! on a fixed spiral (Fibonacci's lattice, mapped to the hemisphere by
//! Malley's method: points even over a disc, lifted onto it). Those
//! that go upwards are towards the sky, and the vertex sees the share
//! of them that leave the landmark without hitting it. A vertex that
//! faces down sees no sky either way and is left at 1. It is a fixed
//! quadrature, not a random one: the same landmark gives the same
//! numbers every time (README, "Randomness").
//!
//! Each level of detail is baked against its own triangles: a coarse
//! level that has left out the girders' bracing hides as much of the
//! sky as it has.
//!
//! What it leaves out: the terrain, which hides nothing above the
//! horizon where the landmarks stand, though a landmark in a valley
//! would see less; other landmarks; and the light the ground and the
//! water under a deck lose, which are not the landmark's to carry
//! (README, "What is still simplified").

use glam::{DVec3, Vec3};

use crate::mesh::Model;

/// Rays from each vertex. With 128 the share a vertex sees is good to
/// a few hundredths, less than the byte it is kept in shows on a deck's
/// underside.
pub const DIRECTIONS: usize = 128;

/// How far out along its normal a ray starts, m, so as not to hit the
/// surface it leaves: well above the rounding of 32-bit positions a
/// kilometre from the origin, a tenth of a millimetre.
const LIFT: f32 = 0.002;

/// The model with how much of the sky each vertex sees past the model
/// itself in each ring's `sky`, which replaces the `light` the
/// generator gave it.
pub fn bake(model: &Model) -> Model {
    bake_on(model, std::thread::available_parallelism().map_or(1, |n| n.get()).min(32))
}

/// `bake` on `threads` threads: one, for whoever bakes many models at
/// once on threads of its own. The result does not depend on how many.
pub fn bake_on(model: &Model, threads: usize) -> Model {
    let mesh = model.mesh();
    let up = (geodesy::local(model.origin).frame * DVec3::NEG_Z).as_vec3();
    let triangles: Vec<[Vec3; 3]> =
        mesh.indices.chunks_exact(3).map(|t| [0, 1, 2].map(|n| mesh.vertices[t[n] as usize].position)).collect();
    let bvh = Bvh::new(&triangles);
    let directions = hemisphere();
    // Vertices at one place facing one way see the same sky, and a
    // swept shape has many: where one sweep ends and the next begins,
    // each has a ring of them. The sky is worked out once for each
    // place and facing, in the order they first come.
    let mut first: std::collections::HashMap<([u32; 3], [u32; 3]), u32> = std::collections::HashMap::new();
    let mut distinct: Vec<u32> = Vec::new();
    let which: Vec<u32> = mesh
        .vertices
        .iter()
        .enumerate()
        .map(|(at, vertex)| {
            let key = (vertex.position.to_array().map(f32::to_bits), vertex.normal.to_array().map(f32::to_bits));
            *first.entry(key).or_insert_with(|| {
                distinct.push(at as u32);
                distinct.len() as u32 - 1
            })
        })
        .collect();
    let seen = |n: usize| {
        let vertex = &mesh.vertices[distinct[n] as usize];
        sky_seen(&bvh, &triangles, vertex.position, vertex.normal, up, &directions)
    };
    let chunk = distinct.len().div_ceil(threads.max(1)).max(1);
    let mut of_distinct = vec![1.0f32; distinct.len()];
    if threads <= 1 {
        for (i, value) in of_distinct.iter_mut().enumerate() {
            *value = seen(i);
        }
    } else {
        std::thread::scope(|scope| {
            for (n, part) in of_distinct.chunks_mut(chunk).enumerate() {
                let seen = &seen;
                scope.spawn(move || {
                    for (i, value) in part.iter_mut().enumerate() {
                        *value = seen(n * chunk + i);
                    }
                });
            }
        });
    }
    let sky: Vec<f32> = which.iter().map(|&n| of_distinct[n as usize]).collect();
    // The mesh's vertices are the rings' in order: `Model::mesh`.
    let mut baked = model.clone();
    let mut next = 0;
    for sweep in &mut baked.sweeps {
        let count = model.templates[sweep.template as usize].vertices.len();
        for ring in &mut sweep.rings {
            ring.sky = sky[next..next + count].to_vec();
            next += count;
        }
    }
    baked
}

/// The share of the sky a point on a surface facing `normal` sees,
/// `up` being straight up there.
fn sky_seen(bvh: &Bvh, triangles: &[[Vec3; 3]], at: Vec3, normal: Vec3, up: Vec3, directions: &[Vec3]) -> f32 {
    if normal.length_squared() < 0.5 {
        return 1.0;
    }
    let (x, y) = normal.any_orthonormal_pair();
    let start = at + normal * LIFT;
    let (mut sky, mut open) = (0, 0);
    for d in directions {
        let ray = (x * d.x + y * d.y + normal * d.z).normalize();
        if ray.dot(up) <= 0.0 {
            continue;
        }
        sky += 1;
        if !bvh.hits(triangles, start, ray) {
            open += 1;
        }
    }
    if sky == 0 { 1.0 } else { open as f32 / sky as f32 }
}

/// `DIRECTIONS` unit vectors over the hemisphere about z, as many in
/// each part as its cosine-weighted share.
pub fn hemisphere() -> Vec<Vec3> {
    let golden = std::f32::consts::PI * (3.0 - 5f32.sqrt());
    (0..DIRECTIONS)
        .map(|i| {
            let r = ((i as f32 + 0.5) / DIRECTIONS as f32).sqrt();
            let angle = i as f32 * golden;
            Vec3::new(r * angle.cos(), r * angle.sin(), (1.0 - r * r).max(0.0).sqrt())
        })
        .collect()
}

/// A bounding volume hierarchy over triangles: boxes in boxes, each
/// split in the middle of its longest side, down to a few triangles.
struct Bvh {
    nodes: Vec<Node>,
    /// The triangles in the order the leaves hold them.
    order: Vec<u32>,
}

struct Node {
    low: Vec3,
    high: Vec3,
    /// A leaf's first triangle in `order` and how many; or, with
    /// `count` 0, where the second child is (the first follows this).
    start: u32,
    count: u32,
}

const LEAF: usize = 4;

/// The most nodes a ray has still to look in at once: see `Bvh::hits`.
const DEEPEST: usize = 64;

impl Bvh {
    fn new(triangles: &[[Vec3; 3]]) -> Bvh {
        let mut bvh = Bvh { nodes: Vec::new(), order: (0..triangles.len() as u32).collect() };
        let centres: Vec<Vec3> = triangles.iter().map(|t| (t[0] + t[1] + t[2]) / 3.0).collect();
        if !triangles.is_empty() {
            bvh.build(triangles, &centres, 0, triangles.len());
        }
        bvh
    }

    fn build(&mut self, triangles: &[[Vec3; 3]], centres: &[Vec3], from: usize, to: usize) -> usize {
        let (mut low, mut high) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for &t in &self.order[from..to] {
            for p in triangles[t as usize] {
                low = low.min(p);
                high = high.max(p);
            }
        }
        let index = self.nodes.len();
        self.nodes.push(Node { low, high, start: from as u32, count: (to - from) as u32 });
        if to - from <= LEAF {
            return index;
        }
        let (mut c_low, mut c_high) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for &t in &self.order[from..to] {
            c_low = c_low.min(centres[t as usize]);
            c_high = c_high.max(centres[t as usize]);
        }
        let extent = c_high - c_low;
        let axis = if extent.x >= extent.y && extent.x >= extent.z { 0 } else if extent.y >= extent.z { 1 } else { 2 };
        // The median along it: halves of equal counts whatever the
        // shape, so the tree is as deep as the logarithm.
        let middle = (from + to) / 2;
        self.order[from..to].select_nth_unstable_by(middle - from, |a, b| centres[*a as usize][axis].total_cmp(&centres[*b as usize][axis]));
        self.build(triangles, centres, from, middle);
        let second = self.build(triangles, centres, middle, to);
        self.nodes[index].start = second as u32;
        self.nodes[index].count = 0;
        index
    }

    /// Whether a ray from `start` along `dir` hits any triangle.
    fn hits(&self, triangles: &[[Vec3; 3]], start: Vec3, dir: Vec3) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        let inverse = dir.recip();
        // The nodes still to look in: at most one for each level of the
        // tree, which halves its triangles at each, so `DEEPEST` holds
        // more triangles than 32 bits count. On the stack: a ray that
        // asked the allocator for its list made every thread wait on it.
        let mut stack = [0usize; DEEPEST];
        let mut held = 1;
        while held > 0 {
            held -= 1;
            let n = stack[held];
            let node = &self.nodes[n];
            // The slab test.
            let a = (node.low - start) * inverse;
            let b = (node.high - start) * inverse;
            let near = a.min(b).max_element().max(0.0);
            let far = a.max(b).min_element();
            if near > far || far.is_nan() {
                continue;
            }
            if node.count > 0 {
                let leaf = &self.order[node.start as usize..(node.start + node.count) as usize];
                if leaf.iter().any(|&t| crosses(&triangles[t as usize], start, dir)) {
                    return true;
                }
            } else {
                stack[held] = n + 1;
                stack[held + 1] = node.start as usize;
                held += 2;
            }
        }
        false
    }
}

/// Whether a ray crosses a triangle in front of where it starts, from
/// either side: Möller and Trumbore, "Fast, Minimum Storage Ray/Triangle
/// Intersection", Journal of Graphics Tools 2(1), 1997.
fn crosses(t: &[Vec3; 3], start: Vec3, dir: Vec3) -> bool {
    let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return false;
    }
    let inverse = 1.0 / det;
    let s = start - t[0];
    let u = s.dot(p) * inverse;
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let q = s.cross(e1);
    let v = dir.dot(q) * inverse;
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    e2.dot(q) * inverse > 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{Ring, Sweep, Template, TemplateVertex, material};

    /// The directions are unit vectors over the upper hemisphere, as
    /// many as the cosine law gives each part: their mean height is
    /// two thirds, the mean of cos over a cosine-weighted hemisphere,
    /// and half of them are within 45 degrees of the zenith.
    #[test]
    fn the_directions_follow_the_cosine_law() {
        let d = hemisphere();
        assert_eq!(d.len(), DIRECTIONS);
        assert!(d.iter().all(|v| (v.length() - 1.0).abs() < 1e-5 && v.z > 0.0));
        let mean = d.iter().map(|v| v.z).sum::<f32>() / d.len() as f32;
        assert!((mean - 2.0 / 3.0).abs() < 0.005, "{mean}");
        let steep = d.iter().filter(|v| v.z > std::f32::consts::FRAC_1_SQRT_2).count();
        assert!((steep as f32 / d.len() as f32 - 0.5).abs() < 0.02);
        // Even round the zenith: no side has much more than another.
        let east = d.iter().filter(|v| v.x > 0.0).count() as f32 / d.len() as f32;
        assert!((east - 0.5).abs() < 0.03, "{east}");
    }

    /// A slab of `width` floating `height` over a floor, both seen from
    /// below and above: a template of the slab's four faces, swept
    /// `length` along x.
    fn slab(origin: DVec3, up: Vec3, along: Vec3, centre: Vec3, half: [f32; 2], length: f32) -> Model {
        let right = up.cross(along).normalize();
        let corner = |u: f32, v: f32, normal: [f32; 3]| TemplateVertex { u, v, normal, material: material::CONCRETE, light: 1.0, across: 0.0 };
        let box_template = Template {
            vertices: vec![
                corner(1.0, -1.0, [1.0, 0.0, 0.0]),
                corner(1.0, 1.0, [1.0, 0.0, 0.0]),
                corner(1.0, 1.0, [0.0, 1.0, 0.0]),
                corner(-1.0, 1.0, [0.0, 1.0, 0.0]),
                corner(-1.0, 1.0, [-1.0, 0.0, 0.0]),
                corner(-1.0, -1.0, [-1.0, 0.0, 0.0]),
                corner(-1.0, -1.0, [0.0, -1.0, 0.0]),
                corner(1.0, -1.0, [0.0, -1.0, 0.0]),
            ],
            edges: vec![[1, 0], [3, 2], [5, 4], [7, 6]],
        };
        let ring = |at: f32| Ring {
            anchor: centre + along * at,
            right,
            up,
            half,
            along: at,
            light: 1.0,
            shape: Vec::new(),
            sky: Vec::new(),
        };
        Model {
            origin,
            tolerance: 0.1,
            lines: Vec::new(),
            templates: vec![box_template],
            sweeps: vec![Sweep { template: 0, reach: length / 2.0, rings: vec![ring(-length / 2.0), ring(length / 2.0)] }],
        }
    }

    /// Under a long deck 10 m wide and 10 m up, a pier's foot in the
    /// middle sees the sky only beyond the deck's edges: from straight
    /// under, a level surface facing up sees the sky past two edges 5 m
    /// off and 10 m up, the share 1 - sin(atan(5 / 10)), 0.553,
    /// hidden. Its top sees all of it.
    #[test]
    fn under_a_deck_little_of_the_sky_is_seen() {
        let origin = DVec3::new(-2_694_000.0, -4_297_000.0, 3_857_000.0);
        let up = (geodesy::local(origin).frame * DVec3::NEG_Z).as_vec3();
        let along = up.any_orthonormal_vector();
        // The deck, and a thin plate on the floor under it.
        let mut model = slab(origin, up, along, up * 10.5, [5.0, 0.5], 400.0);
        let floor = slab(origin, up, along, up * 0.01, [0.5, 0.01], 1.0);
        model.sweeps.push(Sweep { template: 1, ..floor.sweeps[0].clone() });
        model.templates.push(floor.templates[0].clone());
        let baked = bake(&model);
        let mesh = baked.rounded().mesh();
        let top_of = |sweep: usize| {
            let first: usize = baked.sweeps[..sweep].iter().map(|s| s.rings.len() * baked.templates[s.template as usize].vertices.len()).sum();
            // The vertices of the top face of the first ring: 2 and 3.
            [first + 2, first + 3].map(|n| mesh.vertices[n].light)
        };
        for light in top_of(0) {
            assert!(light > 0.99, "the deck's top sees the sky: {light}");
        }
        let expected = 1.0 - (5.0f32 / 10.0).atan().sin();
        for light in top_of(1) {
            assert!((light - expected).abs() < 0.05, "under the deck: {light}, not {expected}");
        }
        // Facing down, it sees no sky either way.
        let under = mesh.vertices[6].light;
        assert_eq!(under, 1.0);
    }

    /// Nothing about the rays changes from one bake to the next.
    #[test]
    fn a_bake_is_the_same_every_time() {
        let origin = DVec3::new(6_378_137.0, 0.0, 0.0);
        let model = slab(origin, Vec3::X, Vec3::Y, Vec3::X * 3.0, [2.0, 1.0], 20.0);
        assert_eq!(bake(&model), bake(&model));
    }
}
