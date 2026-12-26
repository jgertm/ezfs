//! Struts, legs and blades as prisms, and wheels as drums.

use glam::{Mat3, Vec2, Vec3};
use landmark_format::mesh::{FaceVertex, Faces, Section};

use crate::{
    finish, sky,
    soup::Face,
    surface::{Builder, Painted, Slice},
};

/// The long axis of some triangles: the way that their corners are most
/// spread, by repeated products with their covariance.
fn longest(places: &[Vec3]) -> Vec3 {
    let middle = places.iter().sum::<Vec3>() / places.len() as f32;
    let spread = places.iter().fold(Mat3::ZERO, |m, p| {
        let d = *p - middle;
        m + Mat3::from_cols(d * d.x, d * d.y, d * d.z)
    });
    (0..50).fold(Vec3::new(0.61, 0.52, 0.6), |v, _| (spread * v).normalize_or(Vec3::Z))
}

/// A part as a prism of `sides` round its long axis. None for one that is
/// less than a pixel thick where the level is drawn: less than 0.4 of its
/// tolerance, a choice.
pub fn rod(faces: &[Painted], sides: usize, tolerance: f32) -> Option<Faces> {
    let places: Vec<Vec3> = faces.iter().flat_map(|(f, _)| f.at).collect();
    let along = longest(&places);
    let beside = if along.z.abs() < 0.8 { Vec3::Z.cross(along).normalize() } else { Vec3::Y.cross(along).cross(along).normalize() };
    // Its own axes: along, beside and over.
    let own = Mat3::from_cols(along, beside, along.cross(beside));
    let turned: Vec<Painted> = faces.iter().map(|(f, finish)| (Face { at: f.at.map(|p| own.transpose() * p), ..*f }, *finish)).collect();
    let [low, high] = crate::soup::bounds(turned.iter().flat_map(|(f, _)| f.at));
    let size = high - low;
    if size.y.max(size.z) < 0.4 * tolerance || size.x < 2.0 * tolerance {
        return None;
    }
    // One that is a few pixels thick needs no more than four sides.
    let sides = if size.y.max(size.z) < 12.0 * tolerance { 4 } else { sides };
    let mut sections: Vec<(f32, Vec2, Vec2)> = [0.02, 0.2, 0.5, 0.8, 0.98].iter().filter_map(|t| {
        let x = low.x + size.x * t;
        let slice = Slice::of(turned.iter(), 0, x, [1, 2]);
        let [a, b] = slice.bounds();
        (!slice.is_empty()).then_some((x, (a + b) / 2.0, ((b - a) / 2.0).max(Vec2::splat(1e-3))))
    }).collect();
    // Without those between that a straight side goes near.
    let mut n = 1;
    while n + 1 < sections.len() {
        let [a, b, c] = [sections[n - 1], sections[n], sections[n + 1]];
        let t = (b.0 - a.0) / (c.0 - a.0);
        let side = |sense: f32| (a.1 + a.2 * sense).lerp(c.1 + c.2 * sense, t).distance(b.1 + b.2 * sense);
        if side(1.0).max(side(-1.0)) < 0.5 * tolerance { sections.remove(n); } else { n += 1 }
    }
    if sections.len() < 2 {
        return None;
    }
    let finish = common(faces);
    let mut out = Builder::default();
    // As wide in the mean as an ellipse.
    let half_angle = std::f32::consts::PI / sides as f32;
    let wide = half_angle / half_angle.sin();
    let last = sections.len() - 1;
    let round: Vec<Vec2> = (0..sides).map(|k| Vec2::from_angle((k as f32 + 0.5) * 2.0 * half_angle)).collect();
    let mut row = |(x, middle, half): (f32, Vec2, Vec2)| -> Vec<u32> {
        let section = out.section(Section { right: own * Vec3::new(0.0, half.x, 0.0), up: own * Vec3::new(0.0, 0.0, half.y), reach: size.x / 2.0 });
        round.iter().map(|&way| {
            let uv = way * wide;
            let at = middle + half * uv;
            let out_way = (way / half).normalize_or_zero();
            let normal = own * Vec3::new(0.0, out_way.x, out_way.y);
            out.vertex(FaceVertex { position: own * Vec3::new(x, at.x, at.y), uv: uv.clamp(Vec2::NEG_ONE, Vec2::ONE).to_array(), section, normal, material: finish, light: sky(normal.z), texture: [0.0; 2] })
        }).collect()
    };
    // To its ends, which are flat.
    (sections[0].0, sections[last].0) = (low.x, high.x);
    let rows: Vec<Vec<u32>> = sections.iter().map(|&s| row(s)).collect();
    skinned(&mut out, &rows);
    for k in 1..sides as u32 - 1 {
        let [from, to] = [&rows[0], &rows[last]].map(|row| [row[0], row[k as usize], row[k as usize + 1]]);
        out.triangle([from[0], from[2], from[1]]);
        out.triangle(to);
    }
    Some(out.faces)
}

/// The finish of most of some triangles, by area.
pub fn common(faces: &[Painted]) -> u8 {
    let mut areas = [0.0f32; 256];
    faces.iter().for_each(|(f, finish)| areas[usize::from(*finish)] += f.normal().length());
    (0..=255u8).max_by(|a, b| areas[usize::from(*a)].total_cmp(&areas[usize::from(*b)])).expect("a finish")
}

/// Triangles between rows of vertices that go round the way of their axes.
fn skinned(out: &mut Builder, rows: &[Vec<u32>]) {
    for pair in rows.windows(2) {
        for k in 0..pair[0].len() {
            let next = (k + 1) % pair[0].len();
            let [a, b, c, d] = [pair[0][k], pair[0][next], pair[1][next], pair[1][k]];
            for t in [[a, b, c], [a, c, d]] {
                let [p, q, r] = t.map(|n| out.faces.vertices[n as usize].position);
                if (q - p).cross(r - p).length_squared() > 1e-14 {
                    out.triangle(t);
                }
            }
        }
    }
}

/// The share of a wheel's radius that its hub has.
const HUB: f32 = 0.55;

/// The wheels of a leg as one drum across, cut off over `top`, with its hubs
/// where `hubs`.
pub fn drum([low, high]: [Vec3; 2], top: f32, sides: usize, hubs: bool) -> Faces {
    let (middle, half) = ((low + high) / 2.0, (high - low) / 2.0);
    let turn = std::f32::consts::PI / sides as f32;
    let radius = half.z * turn / turn.sin();
    let mut out = Builder::default();
    let section = out.section(Section { right: Vec3::Z * half.z, up: Vec3::X * half.z, reach: half.y });
    // A square one stands on its side.
    let round: Vec<Vec2> = (0..sides).map(|k| Vec2::from_angle((2 * k + 1) as f32 * turn)).collect();
    let mut row = |y: f32, share: f32, normal: Option<Vec3>, material: u8| -> Vec<u32> {
        round.iter().map(|way| {
            // The lowest side is on the ground.
            let flat = Vec3::new(way.y * radius, 0.0, way.x * radius) * share;
            let at = Vec3::new(middle.x + flat.x, y, (middle.z + flat.z).clamp(0.0, top.max(0.0)));
            let normal = normal.unwrap_or(Vec3::new(way.y, 0.0, way.x));
            let uv = [flat.z / half.z, flat.x / half.z].map(|v| v.clamp(-1.0, 1.0));
            out.vertex(FaceVertex { position: at, uv, section, normal, material, light: sky(normal.z), texture: [0.0; 2] })
        }).collect()
    };
    let hub = if hubs { finish::STEEL } else { finish::DARK };
    let (right, left) = (Some(Vec3::NEG_Y), Some(Vec3::Y));
    let inner = if hubs { HUB } else { 0.0 };
    let strips = [
        [row(low.y, 0.0, right, hub), row(low.y, inner, right, hub)],
        [row(low.y, inner, right, finish::DARK), row(low.y, 1.0, right, finish::DARK)],
        [row(low.y, 1.0, None, finish::DARK), row(high.y, 1.0, None, finish::DARK)],
        [row(high.y, 1.0, left, finish::DARK), row(high.y, inner, left, finish::DARK)],
        [row(high.y, inner, left, hub), row(high.y, 0.0, left, hub)],
    ];
    strips.iter().for_each(|strip| skinned(&mut out, strip));
    out.faces
}
