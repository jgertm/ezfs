//! The faces of a solid are as thick as the solid.
//!
//! The page widens a part that is thinner than a pixel and draws it as much
//! fainter (`render/shaders/parts.wgsl`). It measures each sweep alone. A
//! strip of a wall is then a thin part, and the wall lets the background
//! through. Here each flat strip that joins others at its corners gets the
//! size of the body that they make. A pole, a cable or a sheet that joins
//! nothing keeps its own size and its fade.
use glam::{Vec2, Vec3};
use landmark_format::{
    mesh::{Model, Ring, Sweep},
    plan::Plan,
};
use std::collections::HashMap;

/// Corners no farther apart than this along each axis are one, m.
const JOINED: f32 = 0.02;
/// The most half width a strip gets, m. A pixel is not so large within
/// 50 km, and the file keeps a corner to a millimetre of it.
const MOST: f32 = 32.;
/// How many directions of the compass a body is measured across.
const DIRECTIONS: usize = 16;

/// Where the vertices of a ring are from its anchor, along `right` and `up`, m.
fn section(model: &Model, sweep: &Sweep, ring: &Ring) -> Vec<Vec2> {
    let vertices = &model.templates[sweep.template as usize].vertices;
    let at = |(n, v): (usize, &landmark_format::mesh::TemplateVertex)| {
        let uv = ring.shape.get(n).copied().unwrap_or([v.u, v.v]);
        Vec2::from(uv) * Vec2::from(ring.half)
    };
    vertices.iter().enumerate().map(at).collect()
}

/// Whether the points are on one line, to a millimetre.
fn straight(points: &[Vec2]) -> bool {
    let a = points[0];
    let far = points.iter().copied().max_by(|p, q| p.distance(a).total_cmp(&q.distance(a)));
    let line = (far.unwrap_or(a) - a).normalize_or_zero();
    points.iter().all(|p| line.perp_dot(*p - a).abs() < 1e-3)
}

/// The bodies that the corners belong to, as the first corner of each.
struct Bodies(Vec<usize>);

impl Bodies {
    fn of(&mut self, mut n: usize) -> usize {
        while self.0[n] != n {
            self.0[n] = self.0[self.0[n]];
            n = self.0[n];
        }
        n
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.of(a), self.of(b));
        self.0[a.max(b)] = a.min(b);
    }
}

/// Give a ring of no height the height of the wall that it is the foot of.
/// Its part is as thick there as at its other end.
fn raise(model: &mut Model) {
    for n in 0..model.sweeps.len() {
        let rings = &model.sweeps[n].rings;
        let most = rings.iter().fold(Vec2::ZERO, |most, r| most.max(r.half.into()));
        let low = |r: &Ring| r.half != [0.; 2] && Vec2::from(r.half).min_element() == 0.;
        if most.min_element() == 0. || !rings.iter().any(low) {
            continue;
        }
        let sections: Vec<_> = rings.iter().map(|r| section(model, &model.sweeps[n], r)).collect();
        for (ring, section) in model.sweeps[n].rings.iter_mut().zip(sections) {
            ring.half = if ring.half == [0.; 2] { ring.half } else { most.to_array() };
            ring.shape = section.into_iter().map(|p| (p / most).to_array()).collect();
        }
    }
}

/// Give each flat strip half the least width of the body it is a face of.
pub fn thicken(model: &mut Model, plan: &Plan) {
    raise(model);
    let mut corners: Vec<Vec3> = vec![];
    let mut bodies = Bodies(vec![]);
    let mut cells: HashMap<[i32; 3], Vec<usize>> = HashMap::new();
    let mut flat: Vec<(usize, usize, Vec<Vec<Vec2>>)> = vec![];
    for (n, sweep) in model.sweeps.iter().enumerate() {
        let sections: Vec<_> = sweep.rings.iter().map(|r| section(model, sweep, r)).collect();
        if !sections.iter().all(|s| straight(s)) {
            continue;
        }
        let first = corners.len();
        for (ring, section) in sweep.rings.iter().zip(&sections) {
            for p in section {
                let at = ring.anchor + ring.right * p.x + ring.up * p.y;
                let n = corners.len();
                corners.push(at);
                bodies.0.push(first);
                let cell = (at / JOINED).floor().as_ivec3();
                for d in 0..27 {
                    let beside = cell + glam::IVec3::new(d % 3 - 1, d / 3 % 3 - 1, d / 9 - 1);
                    for &other in cells.get(&beside.to_array()).into_iter().flatten() {
                        if (corners[other] - at).abs().max_element() <= JOINED {
                            bodies.join(other, n);
                        }
                    }
                }
                cells.entry(cell.to_array()).or_default().push(n);
            }
        }
        flat.push((n, first, sections));
    }
    let across: Vec<Vec3> = (0..DIRECTIONS)
        .map(|n| (n as f64 * std::f64::consts::PI / DIRECTIONS as f64).sin_cos())
        .map(|(s, c)| (plan.east() * c + plan.north() * s).as_vec3())
        .chain([plan.up().as_vec3()])
        .collect();
    let mut spans: HashMap<usize, Vec<[f32; 2]>> = HashMap::new();
    for (n, at) in corners.iter().enumerate() {
        let body = bodies.of(n);
        let spans = spans.entry(body).or_insert_with(|| vec![[f32::INFINITY, f32::NEG_INFINITY]; across.len()]);
        for (span, axis) in spans.iter_mut().zip(&across) {
            let d = at.dot(*axis);
            *span = [span[0].min(d), span[1].max(d)];
        }
    }
    for (n, first, sections) in flat {
        let half = spans[&bodies.of(first)].iter().map(|s| (s[1] - s[0]) / 2.).fold(MOST, f32::min);
        let sweep = &mut model.sweeps[n];
        sweep.reach = sweep.reach.max(half);
        if sweep.rings.iter().all(|r| r.half[0].min(r.half[1]) >= half || r.half == [0.; 2]) {
            continue;
        }
        for (ring, section) in sweep.rings.iter_mut().zip(sections) {
            if ring.half != [0.; 2] {
                let size = Vec2::from(ring.half).max(Vec2::splat(half));
                ring.half = size.to_array();
                ring.shape = section.into_iter().map(|p| (p / size).to_array()).collect();
            } else {
                ring.shape = vec![[0.; 2]; section.len()];
            }
        }
    }
}
