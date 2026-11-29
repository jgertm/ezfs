//! A building of a tile as triangles: its walls, from a little under
//! its foot to its eaves, and its roof. Made by the page from a tile
//! (`tile::Part`), and by the tests to count and check them.
//!
//! Faces are flat, and share their corners (`mesh`). Pitched roofs are
//! drawn on outlines
//! of four corners that are nearly a rectangle (`rectangle`); on any
//! other outline a pitched roof is drawn flat, halfway up its rise,
//! which is where its volume is.

use glam::{DVec3, Vec3};

use crate::Roof;
use crate::tile::Part;

/// The materials of buildings' faces, as the shaders number them
/// (`render/shaders/materials.wgsl`): above the landmarks' own, out of
/// the way of theirs.
pub mod material {
    /// A building's every face: the shader tells roof from wall by
    /// which way the face is turned.
    pub const WALL: u8 = 200;
}

/// How far walls go below a building's foot, m: the ground drawn at a
/// coarser level is up to a few metres from the finest's, which the foot
/// is on, and a wall must not stop short of it. The landmarks' columns
/// go the same depth (`landmark::girder`).
pub const SINK: f32 = 4.0;

/// How far a rectangle's corners may be from right angles to be drawn
/// with a pitched roof, as the cosine of the angle between its sides.
const SQUARE: f32 = 0.17;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    /// From the tile's origin, ECEF axes, m.
    pub position: Vec3,
    pub normal: Vec3,
    pub material: u8,
    /// Along: the height above the foot; across: the distance around the
    /// outline, from its first corner, m. A roof's: east and north.
    pub texture: [f32; 2],
    /// Where it is across the building's plan, each from -1 to 1 of the
    /// plan's half extents, `reach_right` east and `reach_up` north;
    /// `reach`, half the building's height. What the page widens a part
    /// thinner than a pixel by (`landmark::mesh`, "Drawing thin things").
    pub uv: [f32; 2],
    pub reach_right: Vec3,
    pub reach_up: Vec3,
    pub reach: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

/// East, north and up at a point of the earth, ECEF.
pub fn axes(at: DVec3) -> [DVec3; 3] {
    let g = geodesy::from_ecef(at);
    let (sl, cl) = g.lat.sin_cos();
    let (so, co) = g.lon.sin_cos();
    [DVec3::new(-so, co, 0.0), DVec3::new(-sl * co, -sl * so, cl), DVec3::new(cl * co, cl * so, sl)]
}

/// Where the four corners of an outline that is nearly a rectangle
/// start, so that the side from the first to the second is a long one.
fn rectangle(ring: &[[f32; 2]]) -> Option<usize> {
    if ring.len() != 4 {
        return None;
    }
    for i in 0..4 {
        let (p, q, r) = (ring[i], ring[(i + 1) % 4], ring[(i + 2) % 4]);
        let (u, v) = ([q[0] - p[0], q[1] - p[1]], [r[0] - q[0], r[1] - q[1]]);
        let (lu, lv) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
        if lu < 0.1 || lv < 0.1 || ((u[0] * v[0] + u[1] * v[1]) / (lu * lv)).abs() > SQUARE {
            return None;
        }
    }
    let side = |i: usize| (ring[(i + 1) % 4][0] - ring[i][0]).hypot(ring[(i + 1) % 4][1] - ring[i][1]);
    Some(if side(0) + side(2) >= side(1) + side(3) { 0 } else { 1 })
}

/// Whether an outline turns the same way at every corner.
fn convex(ring: &[[f32; 2]]) -> bool {
    crate::tile::convex(ring)
}

/// A building's faces: walls, and the roof as `Part::roof` and the
/// outline allow. Corners are shared between the faces that meet there:
/// a face's normal is worked out where it is drawn, from how its
/// position changes across the picture, and every vertex's `normal` is
/// up. A building has one material, `material::WALL`; what faces up is
/// its roof.
pub fn mesh(part: &Part, origin: DVec3) -> Mesh {
    let anchor = origin + part.anchor.as_dvec3();
    let [east, north, up] = axes(anchor);
    let (east_f, north_f, up_f) = (east.as_vec3(), north.as_vec3(), up.as_vec3());
    let base = part.anchor;
    let (mut lo, mut hi) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
    for p in part.rings.iter().flatten() {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let half = [((hi[0] - lo[0]) / 2.0).max(0.25), ((hi[1] - lo[1]) / 2.0).max(0.25)];
    let reach = (part.height + part.rise + SINK) / 2.0;
    let mut out = Mesh::default();
    let add = |out: &mut Mesh, p: [f32; 2], z: f32, texture: [f32; 2]| -> u32 {
        out.vertices.push(Vertex {
            position: base + east_f * p[0] + north_f * p[1] + up_f * z,
            normal: up_f,
            material: material::WALL,
            texture,
            uv: [p[0] / half[0], p[1] / half[1]],
            reach_right: east_f * half[0],
            reach_up: north_f * half[1],
            reach,
        });
        (out.vertices.len() - 1) as u32
    };

    let outline = &part.rings[0];
    let pitched = match part.roof {
        Roof::Flat => None,
        Roof::Gabled | Roof::Hipped if part.rings.len() == 1 => rectangle(outline).map(|r| (part.roof, r)),
        Roof::Pyramidal if part.rings.len() == 1 && convex(outline) => Some((Roof::Pyramidal, 0)),
        _ => None,
    };
    let eaves = if pitched.is_some() { part.height } else { part.height + part.rise / 2.0 };

    // Walls: each ring's corners under the foot and at the eaves, the
    // first again at the end, where the distance round comes back. A
    // building no taller than its tile's tolerance has none
    // (`Part::walls`): its roof alone is within the tolerance of it.
    let mut tops: Vec<Vec<u32>> = Vec::new();
    for ring in &part.rings {
        let n = ring.len();
        let mut around = 0.0;
        let mut bottom = Vec::with_capacity(n + 1);
        let mut top = Vec::with_capacity(n + 1);
        for i in 0..=n {
            let p = ring[i % n];
            if i > 0 {
                let q = ring[i - 1];
                around += (p[0] - q[0]).hypot(p[1] - q[1]);
            }
            if part.walls {
                bottom.push(add(&mut out, p, -SINK, [-SINK, around]));
            }
            top.push(add(&mut out, p, eaves, [eaves, around]));
        }
        if part.walls {
            for i in 0..n {
                out.indices.extend([bottom[i], bottom[i + 1], top[i + 1], bottom[i], top[i + 1], top[i]]);
            }
        }
        tops.push(top);
    }

    let top = part.height + part.rise;
    let corner = |i: usize| tops[0][i % outline.len()];
    let midway = |p: [f32; 2], q: [f32; 2], s: f32| [p[0] + (q[0] - p[0]) * s, p[1] + (q[1] - p[1]) * s];
    match pitched {
        Some((Roof::Gabled, start)) | Some((Roof::Hipped, start)) => {
            let at = |k: usize| outline[(start + k) % 4];
            let (a, b, c, d) = (corner(start), corner(start + 1), corner(start + 2), corner(start + 3));
            let (m0, m1) = (midway(at(3), at(0), 0.5), midway(at(1), at(2), 0.5));
            let (r0, r1) = if part.roof == Roof::Gabled {
                (m0, m1)
            } else {
                // Inset from each short side by half the short side, so
                // that all four slopes are as steep.
                let long = (at(1)[0] - at(0)[0]).hypot(at(1)[1] - at(0)[1]);
                let short = (at(3)[0] - at(0)[0]).hypot(at(3)[1] - at(0)[1]);
                let t = (short / 2.0 / long).min(0.5);
                (midway(m0, m1, t), midway(m0, m1, 1.0 - t))
            };
            let across = |p: [f32; 2]| (p[0] - at(0)[0]).hypot(p[1] - at(0)[1]);
            let (i0, i1) = (add(&mut out, r0, top, [top, across(r0)]), add(&mut out, r1, top, [top, across(r1)]));
            out.indices.extend([a, b, i1, a, i1, i0, c, d, i0, c, i0, i1, b, c, i1, d, a, i0]);
        }
        Some((Roof::Pyramidal, _)) => {
            let n = outline.len() as f32;
            let apex = [outline.iter().map(|p| p[0]).sum::<f32>() / n, outline.iter().map(|p| p[1]).sum::<f32>() / n];
            let i = add(&mut out, apex, top, [top, 0.0]);
            for k in 0..outline.len() {
                out.indices.extend([corner(k), corner(k + 1), i]);
            }
        }
        _ => {
            // Flat: the outline less its courtyards, over the walls' tops.
            let flat: Vec<u32> = tops.iter().flat_map(|t| t[..t.len() - 1].iter().copied()).collect();
            out.indices.extend(part.roof_triangles.iter().map(|&i| flat[i as usize]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;

    fn part(roof: Roof, ring: Vec<[f32; 2]>) -> Part {
        let rings = vec![ring];
        let roof_triangles = crate::shape::triangulate(&rings.iter().map(|r| r.iter().map(|p| [p[0] as f64, p[1] as f64]).collect()).collect::<Vec<_>>()).unwrap();
        Part { kind: Kind::House, roof, fade: [100.0, 200.0], look: 0.5, anchor: Vec3::ZERO, height: 5.0, rise: 2.0, rings, roof_triangles, walls: true, wall: 0, roofing: 5 }
    }

    /// Each triangle's normal, from its corners.
    fn normals(m: &Mesh) -> Vec<Vec3> {
        m.indices.chunks(3).map(|t| {
            let p = t.iter().map(|&i| m.vertices[i as usize].position).collect::<Vec<_>>();
            (p[1] - p[0]).cross(p[2] - p[0]).normalize()
        }).collect()
    }

    #[test]
    fn a_box_and_its_roofs() {
        let origin = geodesy::to_ecef(geodesy::Geodetic::from_degrees(37.44, -122.11, 0.0));
        let up = axes(origin)[2].as_vec3();
        let ring = vec![[-5.0, -3.0], [5.0, -3.0], [5.0, 3.0], [-5.0, 3.0]];
        let flat = mesh(&part(Roof::Flat, ring.clone()), origin);
        // Four walls of two triangles, two for the roof; ten corners.
        assert_eq!(flat.indices.len() / 3, 10);
        assert_eq!(flat.vertices.len(), 10);
        for roof in [Roof::Gabled, Roof::Hipped, Roof::Pyramidal] {
            let m = mesh(&part(roof, ring.clone()), origin);
            let highest = m.vertices.iter().map(|v| v.position.dot(up)).fold(f32::MIN, f32::max);
            assert!((highest - 7.0).abs() < 1e-3, "{roof:?}");
            // Every face faces out of the building or up.
            for (t, n) in m.indices.chunks(3).zip(normals(&m)) {
                let middle = t.iter().map(|&i| m.vertices[i as usize].position).sum::<Vec3>() / 3.0;
                let level = middle - up * middle.dot(up);
                assert!(n.dot(level) > -1e-3 || n.dot(up) > 0.5, "{roof:?}: a face turned in");
                assert!(n.dot(up) > -1e-3, "{roof:?}: a face turned down");
            }
        }
        assert_eq!(mesh(&part(Roof::Gabled, ring.clone()), origin).indices.len() / 3, 8 + 4 + 2);
    }
}
