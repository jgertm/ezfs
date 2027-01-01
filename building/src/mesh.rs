//! A building of a tile as triangles: its walls, from a little under
//! its foot to its eaves, and its roof. Made by the page from a tile
//! (`tile::Part`), and by the tests to count and check them.
//!
//! Faces are flat, and share their corners (`mesh`). Pitched roofs are
//! drawn on nearly rectangular four-corner outlines and simple
//! orthogonal L outlines, and a hipped roof that is not a house's on any
//! outline (`hip`). Other outlines are drawn flat halfway up the rise,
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
    [
        DVec3::new(-so, co, 0.0),
        DVec3::new(-sl * co, -sl * so, cl),
        DVec3::new(cl * co, cl * so, sl),
    ]
}

/// Where the four corners of an outline that is nearly a rectangle
/// start, so that the side from the first to the second is a long one.
pub(crate) fn rectangle(ring: &[[f32; 2]]) -> Option<usize> {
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
    let side =
        |i: usize| (ring[(i + 1) % 4][0] - ring[i][0]).hypot(ring[(i + 1) % 4][1] - ring[i][1]);
    Some(if side(0) + side(2) >= side(1) + side(3) {
        0
    } else {
        1
    })
}

/// Two overlapping nearly rectangular wings of a six-corner L.
/// Intersections stay on the original edges, so file quantization or
/// small mapping deviations cannot leave gaps above the exterior walls.
pub(crate) fn wings(ring: &[[f32; 2]]) -> Option<[[[f32; 2]; 4]; 2]> {
    if ring.len() != 6 {
        return None;
    }
    let p: Vec<_> = ring.iter().map(|&p| glam::Vec2::from_array(p)).collect();
    let mut concave = None;
    for i in 0..6 {
        let u = (p[i] - p[(i + 5) % 6]).normalize_or_zero();
        let v = (p[(i + 1) % 6] - p[i]).normalize_or_zero();
        if u == glam::Vec2::ZERO || v == glam::Vec2::ZERO || u.dot(v).abs() > SQUARE {
            return None;
        }
        if u.perp_dot(v) < 0.0 {
            if concave.is_some() {
                return None;
            }
            concave = Some(i);
        }
    }
    let c = concave?;
    let at = |k: usize| p[(c + 3 + k) % 6];
    let (a, b, c, d, e, f) = (at(0), at(1), at(2), at(3), at(4), at(5));
    let intersect = |a: glam::Vec2, b: glam::Vec2, c: glam::Vec2, d: glam::Vec2| {
        let u = b - a;
        let v = d - c;
        let divisor = u.perp_dot(v);
        if divisor.abs() < 0.0001 {
            return None;
        }
        let t = (c - a).perp_dot(v) / divisor;
        (t > 0.0 && t < 1.0).then_some(a + u * t)
    };
    let g = intersect(a, f, c, d)?;
    let h = intersect(a, b, e, d)?;
    let rects = [
        [a, b, c, g].map(|p| p.to_array()),
        [a, h, e, f].map(|p| p.to_array()),
    ];
    if rects.iter().all(|r| rectangle(r).is_some()) {
        Some(rects)
    } else {
        None
    }
}

// A roof facet in plan, z in fractions of the rise. Subtract the part
// hidden under another facet's footprint and plane. The surviving
// polygons form the upper envelope: intersecting wings share a valley,
// with no internal roof faces or coplanar overlapping triangles.
fn joined_roof(rects: &[[[f32; 2]; 4]; 2], roof: Roof) -> Vec<Vec<Vec3>> {
    let mut facets = Vec::<Vec<Vec3>>::new();
    for rect in rects {
        let start = rectangle(rect).unwrap();
        let p = |i: usize| glam::Vec2::from_array(rect[(start + i) % 4]);
        let (a, b, c, d) = (p(0), p(1), p(2), p(3));
        let (m, n) = ((a + d) * 0.5, (b + c) * 0.5);
        let t = if roof == Roof::Hipped {
            ((d - a).length() * 0.5 / (b - a).length()).min(0.5)
        } else {
            0.0
        };
        let (r, s) = (m.lerp(n, t).extend(1.0), m.lerp(n, 1.0 - t).extend(1.0));
        let (a, b, c, d) = (a.extend(0.0), b.extend(0.0), c.extend(0.0), d.extend(0.0));
        for facet in [
            vec![a, b, s, r],
            vec![c, d, r, s],
            vec![b, c, s],
            vec![d, a, r],
        ] {
            if (facet[1] - facet[0]).cross(facet[2] - facet[0]).z > 0.0001 {
                let normal = (facet[1] - facet[0]).cross(facet[2] - facet[0]);
                if facet.len() == 4 && normal.dot(facet[3] - facet[0]).abs() > 0.00001 {
                    facets.push(vec![facet[0], facet[1], facet[2]]);
                    facets.push(vec![facet[0], facet[2], facet[3]]);
                } else {
                    facets.push(facet);
                }
            }
        }
    }
    fn split(poly: &[Vec3], plane: Vec3, offset: f32) -> (Vec<Vec3>, Vec<Vec3>) {
        let mut inside = Vec::new();
        let mut outside = Vec::new();
        for i in 0..poly.len() {
            let a = poly[i];
            let b = poly[(i + 1) % poly.len()];
            let da = plane.dot(a) + offset;
            let db = plane.dot(b) + offset;
            if da >= 0.0 {
                inside.push(a)
            } else {
                outside.push(a)
            }
            if (da >= 0.0) != (db >= 0.0) {
                let p = a.lerp(b, da / (da - db));
                inside.push(p);
                outside.push(p);
            }
        }
        (inside, outside)
    }
    let mut result = Vec::new();
    for (i, facet) in facets.iter().enumerate() {
        let mut pieces = vec![facet.to_vec()];
        for (j, other) in facets.iter().enumerate() {
            if i == j {
                continue;
            }
            let normal = (other[1] - other[0]).cross(other[2] - other[0]);
            let mut planes = Vec::new();
            for k in 0..other.len() {
                let a = other[k];
                let b = other[(k + 1) % other.len()];
                let n = Vec3::new(a.y - b.y, b.x - a.x, 0.0);
                planes.push((n, -n.dot(a)));
            }
            // Other's roof lies above this facet. Equal planes belong
            // to the first facet only, avoiding duplicate roof surfaces.
            planes.push((
                -normal,
                normal.dot(other[0]) + if j < i { 0.000001 } else { -0.000001 },
            ));
            let mut next = Vec::new();
            for piece in pieces {
                let mut overlap = piece.clone();
                for &(n, d) in &planes {
                    overlap = split(&overlap, n, d).0;
                    if overlap.len() < 3 {
                        break;
                    }
                }
                let area = |poly: &[Vec3]| {
                    (1..poly.len().saturating_sub(1))
                        .map(|k| (poly[k] - poly[0]).cross(poly[k + 1] - poly[0]).z.abs() * 0.5)
                        .sum::<f32>()
                };
                if area(&overlap) < 0.00001 {
                    next.push(piece);
                    continue;
                }
                let mut remaining = piece;
                for &(n, d) in &planes {
                    let (inside, outside) = split(&remaining, n, d);
                    if outside.len() >= 3 {
                        next.push(outside);
                    }
                    remaining = inside;
                    if remaining.len() < 3 {
                        break;
                    }
                }
            }
            pieces = next;
        }
        for mut poly in pieces {
            loop {
                if poly.len() < 3 {
                    break;
                }
                let redundant = (0..poly.len()).find(|&k| {
                    let a = poly[(k + poly.len() - 1) % poly.len()];
                    let b = poly[k];
                    let c = poly[(k + 1) % poly.len()];
                    (b - a).cross(c - b).length() < 0.00001
                });
                match redundant {
                    Some(k) => {
                        poly.remove(k);
                    }
                    None => break,
                }
            }
            if poly.len() >= 3 {
                result.push(poly);
            }
        }
    }
    result
}

/// Whether an outline turns the same way at every corner.
fn convex(ring: &[[f32; 2]]) -> bool {
    crate::tile::convex(ring)
}

/// The hipped roof of any building but a house: as steep as
/// `rules::PITCH` from every wall, and level where it has risen `rise`.
fn hipped(part: &Part) -> Option<crate::hip::Hip> {
    if part.roof != Roof::Hipped || part.kind == crate::Kind::House || part.rise <= 0.0 {
        return None;
    }
    let rings: Vec<Vec<[f64; 2]>> = part.rings.iter().map(|r| r.iter().map(|p| [p[0] as f64, p[1] as f64]).collect()).collect();
    crate::hip::hip(&rings, (part.rise as f64 + SPARE_RISE) / crate::rules::PITCH)
}

/// How far a hipped roof may pass its rise, m: the file's decimetre of rise
/// must not leave a ridge a level strip.
const SPARE_RISE: f64 = 0.06;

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
    let half = [
        ((hi[0] - lo[0]) / 2.0).max(0.25),
        ((hi[1] - lo[1]) / 2.0).max(0.25),
    ];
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
    let joined = if part.rings.len() == 1 && matches!(part.roof, Roof::Gabled | Roof::Hipped) {
        wings(outline)
    } else {
        None
    };
    let pitched = match part.roof {
        Roof::Flat => None,
        Roof::Gabled | Roof::Hipped if part.rings.len() == 1 => {
            rectangle(outline).map(|r| (part.roof, r))
        }
        Roof::Pyramidal if part.rings.len() == 1 && convex(outline) => Some((Roof::Pyramidal, 0)),
        _ => None,
    };
    let hip = hipped(part);
    let profile = crate::commercial::Profile::of(part);
    let bays = profile.map_or(1.0, |p| p.bay_scale());
    let detail = profile.and_then(|p| p.roof(part));
    let eaves = if let Some(detail) = detail.as_ref().filter(|d| !d.parapet) {
        detail.shoulder
    } else if pitched.is_some() || joined.is_some() || hip.is_some() {
        part.height
    } else {
        part.height + part.rise / 2.0
    };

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
                bottom.push(add(&mut out, p, -SINK, [-SINK, around * bays]));
            }
            top.push(add(&mut out, p, eaves, [eaves, around * bays]));
        }
        if part.walls {
            for i in 0..n {
                out.indices.extend([
                    bottom[i],
                    bottom[i + 1],
                    top[i + 1],
                    bottom[i],
                    top[i + 1],
                    top[i],
                ]);
            }
        }
        tops.push(top);
    }

    let top = part.height + part.rise;
    let corner = |i: usize| tops[0][i % outline.len()];

    if let Some(detail) = detail {
        let (rim_height, cap_height) = if detail.parapet {
            (top, detail.shoulder)
        } else {
            (detail.shoulder, top)
        };
        let mut around = 0.0;
        // Keep a parapet's inner lining below the window grid.
        let window_origin = if detail.parapet { top + SINK } else { 0.0 };
        let mut rim = [0; 5];
        let mut cap = [0; 5];
        for i in 0..=4 {
            let p = detail.inset[i % 4];
            if i > 0 {
                let q = detail.inset[i - 1];
                around += (p[0] - q[0]).hypot(p[1] - q[1]) * bays;
            }
            rim[i] = add(&mut out, p, rim_height, [rim_height - window_origin, around]);
            cap[i] = add(&mut out, p, cap_height, [cap_height - window_origin, around]);
        }
        for i in 0..4 {
            let j = i + 1;
            out.indices.extend([
                corner(i), corner(j), rim[j], corner(i), rim[j], rim[i],
                rim[i], rim[j], cap[j], rim[i], cap[j], cap[i],
            ]);
        }
        out.indices.extend(part.roof_triangles.iter().map(|&i| cap[i as usize]));
        return out;
    }
    if let Some(hip) = hip {
        let mut face = |rings: &[Vec<[f64; 3]>]| {
            let plan: Vec<Vec<[f64; 2]>> = rings.iter().map(|r| r.iter().map(|p| [p[0], p[1]]).collect()).collect();
            let Ok(triangles) = crate::shape::triangulate(&plan) else { return };
            let corners: Vec<u32> = rings
                .iter()
                .flatten()
                .map(|p| {
                    let z = part.height + (p[2] * crate::rules::PITCH) as f32;
                    add(&mut out, [p[0] as f32, p[1] as f32], z, [z, p[0] as f32])
                })
                .collect();
            out.indices.extend(triangles.iter().map(|&i| corners[i as usize]));
        };
        for slope in &hip.slopes {
            face(std::slice::from_ref(slope));
        }
        for top in &hip.tops {
            face(&top.iter().map(|r| r.iter().map(|p| [p[0], p[1], hip.reach]).collect()).collect::<Vec<_>>());
        }
        return out;
    }
    let midway =
        |p: [f32; 2], q: [f32; 2], s: f32| [p[0] + (q[0] - p[0]) * s, p[1] + (q[1] - p[1]) * s];
    if let Some(rects) = joined {
        for poly in joined_roof(&rects, part.roof) {
            let indices: Vec<_> = poly
                .iter()
                .map(|p| {
                    let z = part.height + p.z * part.rise;
                    add(&mut out, [p.x, p.y], z, [z, p.x])
                })
                .collect();
            for i in 1..indices.len() - 1 {
                out.indices.extend([indices[0], indices[i], indices[i + 1]]);
            }
            // Close gable ends against the original exterior walls.
            for i in 0..poly.len() {
                let a = poly[i];
                let b = poly[(i + 1) % poly.len()];
                let on_edge = (0..outline.len()).any(|k| {
                    let p = glam::Vec2::from_array(outline[k]);
                    let q = glam::Vec2::from_array(outline[(k + 1) % outline.len()]);
                    let edge = q - p;
                    let length = edge.length();
                    [a.truncate(), b.truncate()].iter().all(|r| {
                        let delta = *r - p;
                        let along = delta.dot(edge) / length;
                        edge.perp_dot(delta).abs() / length < 0.001
                            && along >= -0.001
                            && along <= length + 0.001
                    })
                });
                if on_edge && a.z + b.z > 0.0001 {
                    let low_a = add(&mut out, [a.x, a.y], part.height, [part.height, a.x]);
                    let low_b = add(&mut out, [b.x, b.y], part.height, [part.height, b.x]);
                    out.indices.extend([
                        low_a,
                        low_b,
                        indices[(i + 1) % indices.len()],
                        low_a,
                        indices[(i + 1) % indices.len()],
                        indices[i],
                    ]);
                }
            }
        }
        return out;
    }
    match pitched {
        Some((Roof::Gabled, start)) | Some((Roof::Hipped, start)) => {
            let at = |k: usize| outline[(start + k) % 4];
            let (a, b, c, d) = (
                corner(start),
                corner(start + 1),
                corner(start + 2),
                corner(start + 3),
            );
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
            let (i0, i1) = (
                add(&mut out, r0, top, [top, across(r0)]),
                add(&mut out, r1, top, [top, across(r1)]),
            );
            out.indices
                .extend([a, b, i1, a, i1, i0, c, d, i0, c, i0, i1, b, c, i1, d, a, i0]);
        }
        Some((Roof::Pyramidal, _)) => {
            let n = outline.len() as f32;
            let apex = [
                outline.iter().map(|p| p[0]).sum::<f32>() / n,
                outline.iter().map(|p| p[1]).sum::<f32>() / n,
            ];
            let i = add(&mut out, apex, top, [top, 0.0]);
            for k in 0..outline.len() {
                out.indices.extend([corner(k), corner(k + 1), i]);
            }
        }
        _ => {
            // Narrow flat-roofed houses: a recessed deck behind the
            // parapet. Every vertex stays inside the footprint and
            // below its original top; block LODs use the flat cap.
            let row = part.roof_details
                && part.kind == crate::Kind::House
                && part.roof == Roof::Flat
                && part.rings.len() == 1
                && part.height <= 12.0
                && part.height > 2.0
                && rectangle(outline).is_some_and(|i| {
                    let p = glam::Vec2::from_array(outline[i]);
                    let long = (glam::Vec2::from_array(outline[(i + 1) % 4]) - p).length();
                    let short = (glam::Vec2::from_array(outline[(i + 3) % 4]) - p).length();
                    short < 9.0 && long / short > 1.8
                });
            if row {
                let centre = outline
                    .iter()
                    .map(|p| glam::Vec2::from_array(*p))
                    .sum::<glam::Vec2>()
                    / 4.0;
                let inset: Vec<_> = outline
                    .iter()
                    .map(|p| glam::Vec2::from_array(*p).lerp(centre, 0.04).to_array())
                    .collect();
                let lip: Vec<_> = inset
                    .iter()
                    .map(|&p| add(&mut out, p, eaves, [eaves, p[0]]))
                    .collect();
                let deck: Vec<_> = inset
                    .iter()
                    .map(|&p| add(&mut out, p, eaves - 0.45, [eaves - 0.45, p[0]]))
                    .collect();
                for i in 0..4 {
                    let j = (i + 1) % 4;
                    out.indices.extend([
                        corner(i),
                        corner(j),
                        lip[j],
                        corner(i),
                        lip[j],
                        lip[i],
                        lip[i],
                        lip[j],
                        deck[j],
                        lip[i],
                        deck[j],
                        deck[i],
                    ]);
                }
                out.indices
                    .extend(part.roof_triangles.iter().map(|&i| deck[i as usize]));
                return out;
            }
            // Flat: the outline less its courtyards, over the walls' tops.
            let flat: Vec<u32> = tops
                .iter()
                .flat_map(|t| t[..t.len() - 1].iter().copied())
                .collect();
            out.indices
                .extend(part.roof_triangles.iter().map(|&i| flat[i as usize]));
        }
    }
    out
}

/// How far a building's walls may stay below its height, m: the shoulder of
/// the highest inferred penthouse is 4.5 m down (`commercial::Profile::roof`).
const SHOULDER: f32 = 5.0;

/// What a building with walls takes up, from the tile's origin, m.
#[derive(Clone, Debug)]
pub struct Shape {
    /// The box about its mesh: its middle and its half sides.
    pub centre: Vec3,
    pub half: [Vec3; 3],
    /// A convex outline, and how far up from it nothing passes: whatever goes
    /// up into the space over the one meets a face of the mesh. An empty
    /// outline where it has no such space.
    pub outline: Vec<Vec3>,
    pub rise: Vec3,
}

/// The shape of a building's `mesh`; None where it is a roof alone.
pub fn shape(part: &Part, origin: DVec3) -> Option<Shape> {
    if !part.walls || part.height <= SHOULDER {
        return None;
    }
    let axes = axes(origin + part.anchor.as_dvec3()).map(|axis| axis.as_vec3());
    let at = |p: [f32; 2], z: f32| part.anchor + axes[0] * p[0] + axes[1] * p[1] + axes[2] * z;
    let (low, high) = part.rings.iter().flatten().fold(([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]), |(low, high), p| {
        (std::array::from_fn(|k| low[k].min(p[k])), std::array::from_fn(|k| high[k].max(p[k])))
    });
    let half = [high[0] - low[0], high[1] - low[1], part.height + part.rise + SPARE_RISE as f32 + SINK].map(|side| side / 2.0);
    let closed = part.rings.len() == 1 && crate::tile::convex(&part.rings[0]);
    Some(Shape {
        centre: at([low[0] + half[0], low[1] + half[1]], half[2] - SINK),
        half: std::array::from_fn(|k| axes[k] * half[k]),
        outline: if closed { part.rings[0].iter().map(|&p| at(p, 0.0)).collect() } else { Vec::new() },
        rise: axes[2] * (part.height - SHOULDER),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;

    fn part(roof: Roof, ring: Vec<[f32; 2]>) -> Part {
        let rings = vec![ring];
        let roof_triangles = crate::shape::triangulate(
            &rings
                .iter()
                .map(|r| r.iter().map(|p| [p[0] as f64, p[1] as f64]).collect())
                .collect::<Vec<_>>(),
        )
        .unwrap();
        Part {
            kind: Kind::House,
            roof,
            commercial: false,
            roof_details: true,
            fade: [100.0, 200.0],
            look: 0.5,
            anchor: Vec3::ZERO,
            height: 5.0,
            rise: 2.0,
            rings,
            roof_triangles,
            walls: true,
            wall: 0,
            roofing: 5,
            far: None,
        }
    }

    /// Each triangle's normal, from its corners.
    fn normals(m: &Mesh) -> Vec<Vec3> {
        m.indices
            .chunks(3)
            .map(|t| {
                let p = t
                    .iter()
                    .map(|&i| m.vertices[i as usize].position)
                    .collect::<Vec<_>>();
                (p[1] - p[0]).cross(p[2] - p[0]).normalize()
            })
            .collect()
    }

    #[test]
    fn commercial_meshes_keep_the_envelope_and_change_the_bays() {
        let origin = DVec3::new(6_378_137.0, 0.0, 0.0);
        let ring = vec![[0.0, 0.0], [36.0, 0.0], [36.0, 20.0], [0.0, 20.0]];
        for (height, wall, inset_height) in [(90.0, 22, 4.5), (90.0, 14, 3.2), (24.0, 19, 2.8), (8.0, 16, 0.85)] {
            let mut plain = part(Roof::Flat, ring.clone());
            plain.kind = Kind::Commercial;
            plain.height = height;
            plain.rise = 0.0;
            plain.wall = wall;
            let mut detailed = plain.clone();
            detailed.commercial = true;
            let reference = mesh(&plain, origin);
            let model = mesh(&detailed, origin);
            assert_eq!(model.indices.len(), reference.indices.len() + 16 * 3);
            assert_eq!(model.vertices[2].position, reference.vertices[2].position);
            assert_ne!(model.vertices[2].texture[1], reference.vertices[2].texture[1]);
            assert!(model.vertices.iter().any(|v| (v.position.x - (height - inset_height)).abs() < 0.001));
            assert_eq!(model.vertices.iter().map(|v| v.position.x).reduce(f32::max), Some(height));
            for v in &model.vertices {
                assert!((0.0..=36.0).contains(&v.position.y));
                assert!((0.0..=20.0).contains(&v.position.z));
            }
            let up: Vec<_> = normals(&model).into_iter().filter(|n| n.x > 0.9).collect();
            assert_eq!(up.len(), 10);
            assert!(normals(&model).iter().all(|n| n.is_finite() && n.x >= 0.0));
        }
    }

    #[test]
    fn row_parapet_keeps_mapped_top_and_simplifies_at_distance() {
        let origin = geodesy::to_ecef(geodesy::Geodetic::from_degrees(37.75, -122.48, 0.));
        let up = axes(origin)[2].as_vec3();
        let mut p = part(Roof::Flat, vec![[0., 0.], [7., 0.], [7., 20.], [0., 20.]]);
        p.rise = 0.;
        let near = mesh(&p, origin);
        assert_eq!(near.indices.len() / 3, 26);
        assert!(
            near.vertices
                .iter()
                .all(|v| v.position.dot(up) <= p.height + 0.001)
        );
        assert!(
            near.vertices
                .iter()
                .any(|v| (v.position.dot(up) - (p.height - 0.45)).abs() < 0.001)
        );
        p.roof_details = false;
        assert_eq!(mesh(&p, origin).indices.len() / 3, 10);
        p.roof_details = true;
        p.kind = crate::Kind::Other;
        assert_eq!(mesh(&p, origin).indices.len() / 3, 10);
    }

    #[test]
    fn l_roofs_cover_exact_footprint_with_outward_faces() {
        let ring = vec![
            [0., 0.],
            [20., 0.],
            [20., 7.],
            [8., 7.],
            [8., 16.],
            [0., 16.],
        ];
        let origin = geodesy::to_ecef(geodesy::Geodetic::from_degrees(37.75, -122.48, 0.));
        let up = axes(origin)[2].as_vec3();
        for angle in [0.0_f32, 0.47, 1.8] {
            let rotated: Vec<_> = ring
                .iter()
                .map(|p| {
                    [
                        p[0] * angle.cos() - p[1] * angle.sin(),
                        p[0] * angle.sin() + p[1] * angle.cos(),
                    ]
                })
                .collect();
            for quantum in [0.0_f32, 0.1, 0.2] {
                let rotated: Vec<_> = rotated
                    .iter()
                    .map(|p| {
                        p.map(|v| {
                            if quantum > 0.0 {
                                (v / quantum).round() * quantum
                            } else {
                                v
                            }
                        })
                    })
                    .collect();
                let expected = crate::shape::area(&[rotated
                    .iter()
                    .map(|p| [p[0] as f64, p[1] as f64])
                    .collect()]) as f32;
                let rects = wings(&rotated).unwrap();
                for roof in [Roof::Gabled, Roof::Hipped] {
                    let polygons = joined_roof(&rects, roof);
                    let area: f32 = polygons
                        .iter()
                        .map(|poly| {
                            (1..poly.len() - 1)
                                .map(|i| (poly[i] - poly[0]).cross(poly[i + 1] - poly[0]).z * 0.5)
                                .sum::<f32>()
                        })
                        .sum();
                    assert!(
                        (area - expected).abs() < 0.01,
                        "{roof:?}: roof area {area} vs {expected}"
                    );
                    let m = mesh(&part(roof, rotated.clone()), origin);
                    assert!(
                        m.indices.len() / 3 < 180,
                        "joined roof cost: {} triangles",
                        m.indices.len() / 3
                    );
                    for t in m.indices.chunks_exact(3) {
                        let a = m.vertices[t[0] as usize].position;
                        let b = m.vertices[t[1] as usize].position;
                        let c = m.vertices[t[2] as usize].position;
                        assert!((b - a).cross(c - a).dot(up) > -0.001, "downward roof");
                    }
                    let max = m
                        .vertices
                        .iter()
                        .map(|v| v.position.dot(up))
                        .fold(f32::MIN, f32::max);
                    assert!((max - 7.).abs() < 0.001);
                }
            }
        }
        assert!(
            wings(&[
                [0., 0.],
                [20., 0.],
                [20., 7.],
                [10., 9.],
                [8., 16.],
                [0., 16.]
            ])
            .is_none()
        );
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
            let highest = m
                .vertices
                .iter()
                .map(|v| v.position.dot(up))
                .fold(f32::MIN, f32::max);
            assert!((highest - 7.0).abs() < 1e-3, "{roof:?}");
            // Every face faces out of the building or up.
            for (t, n) in m.indices.chunks(3).zip(normals(&m)) {
                let middle = t
                    .iter()
                    .map(|&i| m.vertices[i as usize].position)
                    .sum::<Vec3>()
                    / 3.0;
                let level = middle - up * middle.dot(up);
                assert!(
                    n.dot(level) > -1e-3 || n.dot(up) > 0.5,
                    "{roof:?}: a face turned in"
                );
                assert!(n.dot(up) > -1e-3, "{roof:?}: a face turned down");
            }
        }
        assert_eq!(
            mesh(&part(Roof::Gabled, ring.clone()), origin)
                .indices
                .len()
                / 3,
            8 + 4 + 2
        );
    }

    /// Every kind of building is within the box of its shape, and a ray from its
    /// closed space to the sun meets a face towards the sun.
    #[test]
    fn a_building_is_closed_where_its_shape_says() {
        let origin = DVec3::new(-2_704_565.9, -4_260_598.0, 3_887_370.1);
        let up = axes(origin)[2].as_vec3();
        let rings = [vec![[0.0f32, 0.0], [36.0, 0.0], [36.0, 20.0], [0.0, 20.0]], vec![[0.0, 0.0], [30.0, 4.0], [34.0, 26.0], [12.0, 32.0], [-6.0, 18.0]], vec![[0.0, 0.0], [30.0, 0.0], [30.0, 30.0], [20.0, 30.0], [20.0, 10.0], [0.0, 10.0]]];
        let mut shaped = 0;
        for (n, (ring, roof, height, commercial)) in rings.iter().flat_map(|ring| Roof::ALL.into_iter().flat_map(move |roof| [16.0f32, 40.0, 90.0].into_iter().flat_map(move |height| [false, true].map(|commercial| (ring, roof, height, commercial))))).enumerate() {
            let plan: Vec<[f64; 2]> = ring.iter().map(|p| p.map(f64::from)).collect();
            let part = Part {
                kind: if commercial { Kind::Commercial } else { Kind::Other },
                roof,
                commercial,
                roof_details: true,
                fade: [100.0, 200.0],
                look: 0.5,
                anchor: Vec3::new(30.0, -20.0, 10.0),
                height,
                rise: if roof == Roof::Flat { 0.0 } else { 4.0 },
                rings: vec![ring.clone()],
                roof_triangles: crate::shape::triangulate(&[plan]).unwrap(),
                walls: true,
                wall: (n % 20) as u8,
                roofing: 5,
                far: None,
            };
            let model = mesh(&part, origin);
            let tall = shape(&part, origin).unwrap();
            for v in &model.vertices {
                let from = v.position - tall.centre;
                assert!(tall.half.iter().all(|half| from.dot(*half).abs() <= half.length_squared() + 0.01 * half.length()), "{roof:?} {height}");
            }
            assert_eq!(tall.outline.is_empty(), ring.len() == 6);
            if tall.outline.is_empty() {
                continue;
            }
            shaped += 1;
            let middle = tall.outline.iter().sum::<Vec3>() / tall.outline.len() as f32;
            for i in 0..600u32 {
                let any = |stream: u32| noise::xxh32(stream, &[n as u32, i]) as f32 / 2.0_f32.powi(32);
                let corner = (any(0) * tall.outline.len() as f32) as usize;
                let edge = tall.outline[corner].lerp(tall.outline[(corner + 1) % tall.outline.len()], any(1));
                let from = middle.lerp(edge, any(2).sqrt() * 0.999) + tall.rise * (0.001 + 0.998 * any(3));
                let across = (axes(origin)[0].as_vec3() * (any(4) * 6.3).cos() + axes(origin)[1].as_vec3() * (any(4) * 6.3).sin()).normalize();
                let elevation = 0.01 + 1.4 * any(5);
                let sun = across * elevation.cos() + up * elevation.sin();
                let met = model.indices.chunks_exact(3).any(|t| {
                    let [a, b, c] = std::array::from_fn(|k| model.vertices[t[k] as usize].position - from);
                    // Its face is towards the sun, and the ray is inside all three sides.
                    let normal = (b - a).cross(c - a);
                    let sides = [a.cross(b).dot(sun), b.cross(c).dot(sun), c.cross(a).dot(sun)];
                    normal.dot(sun) > 0.0 && normal.dot(a) >= 0.0 && sides.iter().all(|&side| side >= -1e-2)
                });
                assert!(met, "{roof:?}, {height} m, commercial {commercial}, {} corners: {from} towards {sun}", ring.len());
            }
        }
        assert_eq!(shaped, 48);
    }
}
