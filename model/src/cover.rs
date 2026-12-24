//! A model as a handful of boxes: a stand-in for its shape where the
//! triangles themselves are too many, such as casting its shadow.

use glam::Vec3;

use crate::{Model, rest, triangles};

/// An axis-aligned box in the model frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    const EMPTY: Aabb = Aabb {
        min: Vec3::INFINITY,
        max: Vec3::NEG_INFINITY,
    };

    fn with(self, point: Vec3) -> Aabb {
        Aabb {
            min: self.min.min(point),
            max: self.max.max(point),
        }
    }

    fn is_empty(&self) -> bool {
        self.min.x > self.max.x
    }

    pub fn center(&self) -> Vec3 {
        (self.min + self.max) / 2.0
    }

    pub fn half(&self) -> Vec3 {
        (self.max - self.min) / 2.0
    }

    pub fn contains(&self, point: Vec3, slack: f32) -> bool {
        (point - self.center()).abs().cmple(self.half() + slack).all()
    }

    /// Volume, m^3, with every side padded so that a flat box still
    /// counts for something.
    pub fn volume(&self) -> f32 {
        let size = self.max - self.min + PADDING;
        size.x * size.y * size.z
    }
}

const PADDING: f32 = 0.02;

/// Planes tried along each axis of a box when looking for its best cut.
const CUTS: usize = 7;

type Polygon = Vec<Vec3>;

/// Cuts a convex polygon with the plane `point[axis] = at` and hands the
/// corners of the piece on each side to `low` and `high`, in order.
fn cut(polygon: &[Vec3], axis: usize, at: f32, mut low: impl FnMut(Vec3), mut high: impl FnMut(Vec3)) {
    for (i, &a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        let (da, db) = (a[axis] - at, b[axis] - at);
        if da <= 0.0 {
            low(a);
        }
        if da >= 0.0 {
            high(a);
        }
        if da * db < 0.0 {
            let crossing = a + (b - a) * (da / (da - db));
            low(crossing);
            high(crossing);
        }
    }
}

/// Some of the model's surface, and the box around it.
struct Piece {
    polygons: Vec<Polygon>,
    bounds: Aabb,
    /// The best plane to cut it with: axis, position, and how much smaller
    /// the two boxes are together than the one.
    best: Option<(usize, f32, f32)>,
}

fn piece(polygons: Vec<Polygon>) -> Piece {
    let bounds = polygons.iter().flatten().fold(Aabb::EMPTY, |b, &p| b.with(p));
    let candidates = (0..3).flat_map(|axis| {
        (1..=CUTS).map(move |k| {
            (axis, bounds.min[axis] + (bounds.max[axis] - bounds.min[axis]) * k as f32 / (CUTS + 1) as f32)
        })
    });
    let best = candidates
        .filter_map(|(axis, at)| {
            let (mut low, mut high) = (Aabb::EMPTY, Aabb::EMPTY);
            for polygon in &polygons {
                cut(polygon, axis, at, |p| low = low.with(p), |p| high = high.with(p));
            }
            let gain = bounds.volume() - low.volume() - high.volume();
            (!low.is_empty() && !high.is_empty() && gain > 0.0).then_some((axis, at, gain))
        })
        .max_by(|a, b| a.2.total_cmp(&b.2));
    Piece { polygons, bounds, best }
}

fn split(whole: Piece, axis: usize, at: f32) -> [Piece; 2] {
    let (mut low, mut high) = (Vec::new(), Vec::new());
    for polygon in &whole.polygons {
        let (mut below, mut above) = (Polygon::new(), Polygon::new());
        cut(polygon, axis, at, |p| below.push(p), |p| above.push(p));
        // A piece that only touches the plane has no area.
        for (part, side) in [(below, &mut low), (above, &mut high)] {
            if part.len() >= 3 {
                side.push(part);
            }
        }
    }
    [piece(low), piece(high)]
}

/// At most `max` boxes that together contain the whole model in its rest
/// pose, without the parts of any armament, fitted as closely as that many boxes allow.
///
/// Starts from one box around everything and keeps cutting, in two,
/// whichever box and plane leaves the least volume, with the triangles
/// cut along the plane: a slanted strut ends up as a staircase of small
/// boxes instead of one that spans it corner to corner.
pub fn cover(model: &Model, max: usize) -> Vec<Aabb> {
    let placed = rest(model);
    let polygons: Vec<Polygon> = (0..model.nodes.len())
        .filter(|&node| model.nodes[node].armament.is_none())
        .flat_map(|node| {
            let to_model = placed[node];
            triangles(model, node)
                .map(move |corners| corners.map(|p| to_model.transform_point3(p)).to_vec())
        })
        .collect();
    if polygons.is_empty() || max == 0 {
        return Vec::new();
    }
    let mut pieces = vec![piece(polygons)];
    while pieces.len() < max {
        let gain = |p: &Piece| p.best.map_or(0.0, |(_, _, gain)| gain);
        let (index, _) = pieces
            .iter()
            .enumerate()
            .max_by(|a, b| gain(a.1).total_cmp(&gain(b.1)))
            .expect("there is at least one piece");
        let Some((axis, at, _)) = pieces[index].best else {
            break;
        };
        let whole = pieces.swap_remove(index);
        pieces.extend(split(whole, axis, at));
    }
    pieces.into_iter().map(|p| p.bounds).filter(|b| !b.is_empty()).collect()
}
