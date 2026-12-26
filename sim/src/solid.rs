//! What an aircraft can strike: shapes of triangles at places on the
//! earth, and the test of an aircraft's motion against them.
//!
//! A `Solid` is a `Shape`, triangles in a tree of boxes, at an origin in
//! ECEF: a landmark, a tile of buildings, or a wood, which is one tree at
//! many places. `solids` makes them from the shapes that the game draws.
//!
//! An aircraft is its `Skeleton`: convex pieces, each up to four corners
//! with a radius about them, and the part each belongs to. A piece moves
//! from one state to the next. Its corners at both ends of the step span
//! the space it went through, and it strikes a triangle that comes closer
//! to that space than its radius (Gilbert, Johnson and Keerthi, "A fast
//! procedure for computing the distance between complex objects in
//! three-dimensional space", IEEE J. Robotics and Automation 4, 1988). So
//! a wire is struck at any speed, and what the drawn shape clears is
//! missed.
//!
//! The wheels are not pieces: a wheel rolls on what it meets. The pieces
//! are thinner than the drawn aircraft by some centimetres, never thicker.

use std::sync::Arc;

use glam::{DMat3, DVec3, Quat, Vec3};

use crate::aircraft::Aircraft;
use crate::damage::{Damage, PARTS, Part};
use crate::state::State;

/// Triangles, for the search of those near a place.
#[derive(Clone, Debug, Default)]
pub struct Shape {
    corners: Vec<Vec3>,
    triangles: Vec<[u32; 3]>,
    tree: Tree,
}

/// Boxes about things, by halves.
#[derive(Clone, Debug, Default)]
struct Tree {
    nodes: Vec<Node>,
    /// The things of the leaves, by number.
    things: Vec<u32>,
}

/// A box. A leaf has `count` things from `first`; another box has two, the
/// one after it and the one at `first`.
#[derive(Clone, Copy, Debug)]
struct Node {
    low: Vec3,
    high: Vec3,
    first: u32,
    count: u32,
}

/// The most things in a leaf.
const LEAF: usize = 4;

impl Tree {
    fn new(boxes: &[(Vec3, Vec3)]) -> Tree {
        let mut tree = Tree { nodes: Vec::with_capacity(boxes.len() / 2 + 1), things: (0..boxes.len() as u32).collect() };
        if !boxes.is_empty() {
            let mut things = std::mem::take(&mut tree.things);
            tree.split(boxes, &mut things, 0);
            tree.things = things;
        }
        tree
    }

    fn split(&mut self, boxes: &[(Vec3, Vec3)], things: &mut [u32], first: u32) {
        let around = |all: &[u32]| all.iter().map(|&n| boxes[n as usize]).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |a, b| (a.0.min(b.0), a.1.max(b.1)));
        let (low, high) = around(things);
        let at = self.nodes.len();
        self.nodes.push(Node { low, high, first, count: things.len() as u32 });
        if things.len() <= LEAF {
            return;
        }
        let axis = (high - low).max_position();
        let half = things.len() / 2;
        let middle = |n: &u32| boxes[*n as usize].0[axis] + boxes[*n as usize].1[axis];
        things.select_nth_unstable_by(half, |a, b| middle(a).total_cmp(&middle(b)).then(a.cmp(b)));
        let (left, right) = things.split_at_mut(half);
        self.split(boxes, left, first);
        self.nodes[at].first = self.nodes.len() as u32;
        self.nodes[at].count = 0;
        self.split(boxes, right, first + half as u32);
    }

    /// Calls `found` with each thing whose leaf's box meets a box, until it
    /// says that it has enough.
    fn near(&self, low: Vec3, high: Vec3, found: &mut impl FnMut(u32) -> bool) -> bool {
        let mut left = [0u32; 64];
        let mut depth = usize::from(!self.nodes.is_empty());
        while depth > 0 {
            depth -= 1;
            let at = left[depth];
            let node = &self.nodes[at as usize];
            if !(node.low.cmple(high) & node.high.cmpge(low)).all() {
                continue;
            }
            if node.count > 0 {
                let things = &self.things[node.first as usize..(node.first + node.count) as usize];
                if things.iter().any(|&n| found(n)) {
                    return true;
                }
            } else {
                left[depth] = node.first;
                left[depth + 1] = at + 1;
                depth += 2;
            }
        }
        false
    }

    /// Calls `found` with each thing whose leaf's box a way goes through.
    fn along(&self, from: DVec3, way: DVec3, found: &mut dyn FnMut(u32)) {
        // A way along an axis is a hair off it, so that nothing is 0 / 0.
        let rate = way.map(|w| if w == 0.0 { 1e-12 } else { w }).recip();
        let mut left = [0u32; 64];
        let mut depth = usize::from(!self.nodes.is_empty());
        while depth > 0 {
            depth -= 1;
            let at = left[depth];
            let node = &self.nodes[at as usize];
            let (a, b) = ((node.low.as_dvec3() - 0.002 - from) * rate, (node.high.as_dvec3() + 0.002 - from) * rate);
            if a.min(b).max_element().max(0.0) > a.max(b).min_element().min(1.0) {
                continue;
            }
            if node.count > 0 {
                self.things[node.first as usize..(node.first + node.count) as usize].iter().for_each(|&n| found(n));
            } else {
                left[depth] = node.first;
                left[depth + 1] = at + 1;
                depth += 2;
            }
        }
    }
}

/// Where a straight way goes through a surface.
#[derive(Clone, Copy, Debug)]
pub struct Crossing {
    /// The share of the way before it.
    pub at: f64,
    /// The cosine between the way and the surface's outside: negative where
    /// the way goes in.
    pub out: f64,
}

impl Shape {
    /// The shape of some triangles, m from its origin. `indices` names
    /// three corners a triangle.
    pub fn new(corners: Vec<Vec3>, indices: &[u32]) -> Shape {
        let triangles: Vec<[u32; 3]> = indices.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect();
        let boxes: Vec<(Vec3, Vec3)> = triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|n| corners[n as usize]);
                (a.min(b).min(c), a.max(b).max(c))
            })
            .collect();
        Shape { tree: Tree::new(&boxes), corners, triangles }
    }

    pub fn triangles(&self) -> usize {
        self.triangles.len()
    }

    /// The memory it holds, bytes.
    pub fn bytes(&self) -> usize {
        size_of_val(&self.corners[..]) + size_of_val(&self.triangles[..]) + size_of_val(&self.tree.nodes[..]) + size_of_val(&self.tree.things[..])
    }

    fn bounds(&self) -> Option<(Vec3, Vec3)> {
        self.tree.nodes.first().map(|n| (n.low, n.high))
    }

    /// How much of the shape's outside is round a point: 1 inside a closed
    /// shape and 0 outside it, by the solid angles of the triangles (the
    /// generalized winding number, Jacobson and others, ACM Transactions on
    /// Graphics 32(4), 33, 2013; the angle by van Oosterom and Strackee, IEEE
    /// Transactions on Biomedical Engineering 30(2), 125, 1983).
    fn winding(&self, point: Vec3) -> f64 {
        let angle = |t: &[u32; 3]| {
            let [a, b, c] = t.map(|n| (self.corners[n as usize] - point).as_dvec3());
            let (la, lb, lc) = (a.length(), b.length(), c.length());
            2.0 * a.dot(b.cross(c)).atan2(la * lb * lc + a.dot(b) * lc + b.dot(c) * la + c.dot(a) * lb)
        };
        self.triangles.iter().map(angle).sum::<f64>() / (4.0 * std::f64::consts::PI)
    }

    /// Calls `found` with each triangle that a way goes through, in the
    /// shape's own axes (Möller and Trumbore, "Fast, minimum storage
    /// ray/triangle intersection", J. Graphics Tools 2(1), 1997).
    fn crossings(&self, from: DVec3, way: DVec3, found: &mut dyn FnMut(Crossing)) {
        self.tree.along(from, way, &mut |n| {
            let [a, b, c] = self.triangles[n as usize].map(|n| self.corners[n as usize].as_dvec3());
            let (ab, ac, to) = (b - a, c - a, from - a);
            let normal = ab.cross(ac);
            let through = way.dot(normal);
            if through == 0.0 {
                return;
            }
            let side = to.cross(way);
            let (at, u, v) = (-to.dot(normal) / through, -ac.dot(side) / through, ab.dot(side) / through);
            if (0.0..=1.0).contains(&at) && u >= 0.0 && v >= 0.0 && u + v <= 1.0 {
                found(Crossing { at, out: through / (way.length() * normal.length()) });
            }
        });
    }

    /// Whether anything comes closer than `radius` to the space that some
    /// points span, in the shape's own axes.
    fn meets(&self, points: &[DVec3], radius: f64) -> bool {
        let (low, high) = around(points, radius);
        self.tree.near(low, high, &mut |n| {
            let triangle = self.triangles[n as usize].map(|n| self.corners[n as usize]);
            let [a, b, c] = triangle;
            (a.min(b).min(c).cmple(high) & a.max(b).max(c).cmpge(low)).all() && within(points, &triangle.map(Vec3::as_dvec3), radius)
        })
    }
}

/// The box about some points with a radius, rounded outward.
fn around(points: &[DVec3], radius: f64) -> (Vec3, Vec3) {
    let (low, high) = points.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(l, h), p| (l.min(*p), h.max(*p)));
    // An f32 is good to a millimetre at ten kilometres.
    let slack = DVec3::splat(radius + 0.002);
    ((low - slack).as_vec3(), (high + slack).as_vec3())
}

/// One place of a shape: scaled, turned and moved, in that order.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

/// A shape at its place, or at many.
#[derive(Clone, Debug)]
pub struct Solid {
    /// ECEF, m. The shape's axes are ECEF's.
    pub origin: DVec3,
    pub shape: Arc<Shape>,
    /// How far a part goes through it before the part is lost, m.
    pub crush: f64,
    places: Vec<Place>,
    /// Over the places, where there are any.
    tree: Tree,
    /// About all of it, ECEF.
    centre: DVec3,
    radius: f64,
}

/// `Solid::crush` of what buildings and bridges are made of, and of a
/// tree's leaves and branches: estimates.
pub const HARD: f64 = 0.3;
pub const LEAVES: f64 = 2.0;

/// How far behind a surface something is stopped by it, m: a deck is
/// thicker, and a wreck does not go so far in a step.
const THICK: f64 = 1.5;

/// The centre of what lies on a surface is no nearer to it, m: less than half
/// of a fuselage's height.
const BESIDE: f64 = 0.4;

impl Solid {
    /// None for a shape without triangles.
    pub fn new(origin: DVec3, shape: Shape, places: Vec<Place>, crush: f64) -> Option<Solid> {
        let (low, high) = shape.bounds()?;
        let boxes: Vec<(Vec3, Vec3)> = places
            .iter()
            .map(|p| {
                let corner = |n: usize| Vec3::new([low.x, high.x][n & 1], [low.y, high.y][n >> 1 & 1], [low.z, high.z][n >> 2]);
                (0..8).map(|n| p.translation + p.rotation * (p.scale * corner(n))).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |a, c| (a.0.min(c), a.1.max(c)))
            })
            .collect();
        let tree = Tree::new(&boxes);
        let (low, high) = tree.nodes.first().map_or((low, high), |n| (n.low, n.high));
        let middle = 0.5 * (low + high);
        Some(Solid { origin, shape: Arc::new(shape), crush, places, tree, centre: origin + middle.as_dvec3(), radius: (high - middle).length() as f64 })
    }

    /// The memory it holds, bytes.
    pub fn bytes(&self) -> usize {
        self.shape.bytes() + size_of_val(&self.places[..]) + size_of_val(&self.tree.nodes[..]) + size_of_val(&self.tree.things[..])
    }

    /// Its triangles where it stands once, ECEF, m.
    pub fn triangles(&self) -> impl Iterator<Item = [DVec3; 3]> {
        self.shape.triangles.iter().map(|t| t.map(|n| self.origin + self.shape.corners[n as usize].as_dvec3()))
    }

    /// How high its highest point is above the ellipsoid, m, or a little
    /// more where it is at many places.
    pub fn top(&self) -> f64 {
        let middle = crate::geodesy::from_ecef(self.centre);
        let up = crate::geodesy::to_ecef(crate::Geodetic { height: middle.height + 1.0, ..middle }) - self.centre;
        // Over a sphere that is no larger than the earth is curved anywhere.
        let height = |local: DVec3| {
            let off = self.origin + local - self.centre;
            let rise = off.dot(up);
            rise + (off.length_squared() - rise * rise) / (2.0 * 6_335_000.0)
        };
        let highest = |heights: &mut dyn Iterator<Item = f64>| heights.fold(f64::NEG_INFINITY, f64::max);
        middle.height
            + if self.places.is_empty() {
                highest(&mut self.shape.corners.iter().map(|c| height(c.as_dvec3())))
            } else {
                let reach = highest(&mut self.shape.corners.iter().map(|c| c.length().into()));
                highest(&mut self.places.iter().map(|p| height(p.translation.as_dvec3()) + reach * f64::from(p.scale.abs().max_element())))
            }
    }

    /// The surface that stops a ball which comes from one place to another,
    /// ECEF, if it is in the solid there: the way out of it, and how deep the
    /// ball is in. The nearest one that the ball is less than `THICK` behind
    /// or that it has just come through, of those that `centre`, the middle
    /// of what the ball is a part of, is well in front of: what has its nose in a
    /// wall is not held by the wall's top and its foot.
    pub(crate) fn stops(&self, from: DVec3, to: DVec3, radius: f64, centre: DVec3) -> Option<(DVec3, f64)> {
        let (from, to, centre) = (from - self.origin, to - self.origin, centre - self.origin);
        let (low, high) = around(&[from, to], radius + THICK);
        let mut best: Option<(DVec3, f64)> = None;
        let mut triangle = |[a, b, c]: [DVec3; 3]| {
            let normal = (b - a).cross(c - a);
            // Most are seen from behind, and cost no root.
            if (centre - a).dot(normal) <= 0.0 {
                return;
            }
            let out = normal.normalize_or_zero();
            let (was, is) = ((from - a).dot(out), (to - a).dot(out));
            let depth = radius - is;
            if out == DVec3::ZERO || depth <= 0.0 || (centre - a).dot(out) < BESIDE || (is < -THICK && was < 0.0) || best.is_some_and(|(_, b)| b <= depth) {
                return;
            }
            // Over the triangle, where it is or where it came through.
            let at = if is < 0.0 && was > 0.0 { from.lerp(to, was / (was - is)) } else { to - out * is };
            let inside = [(a, b), (b, c), (c, a)].iter().all(|&(p, q)| (q - p).cross(at - p).dot(out) >= 0.0);
            if inside {
                best = Some((out, depth));
            }
        };
        if self.places.is_empty() {
            self.shape.tree.near(low, high, &mut |n| {
                triangle(self.shape.triangles[n as usize].map(|n| self.shape.corners[n as usize].as_dvec3()));
                false
            });
        } else {
            self.tree.near(low, high, &mut |n| {
                let p = &self.places[n as usize];
                let turn = DMat3::from_quat(p.rotation.as_dquat()) * DMat3::from_diagonal(p.scale.as_dvec3());
                let there = |v: DVec3| p.translation.as_dvec3() + turn * v;
                let (back, scale) = (p.rotation.as_dquat().conjugate(), p.scale.as_dvec3());
                let own = |v: DVec3| back * (v - p.translation.as_dvec3()) / scale;
                let (low, high) = around(&[own(from), own(to)], (radius + THICK) / scale.abs().min_element());
                self.shape.tree.near(low, high, &mut |n| {
                    triangle(self.shape.triangles[n as usize].map(|n| there(self.shape.corners[n as usize].as_dvec3())));
                    false
                })
            });
        }
        best
    }

    /// Whether any of it may be within `reach` of a point, ECEF.
    pub(crate) fn near(&self, point: DVec3, reach: f64) -> bool {
        self.centre.distance_squared(point) < (self.radius + reach).powi(2)
    }

    /// Whether a point, ECEF, is inside it. A building has no floor: the
    /// holes under all of them, seen from a point over the ground, take at
    /// most a half from the winding, inside and outside.
    fn holds(&self, point: DVec3) -> bool {
        let local = (point - self.origin).as_vec3();
        let inside = |p: Vec3| self.shape.bounds().is_some_and(|(low, high)| (p.cmpge(low) & p.cmple(high)).all()) && self.shape.winding(p) > 0.25;
        if self.places.is_empty() {
            return inside(local);
        }
        self.tree.near(local, local, &mut |n| {
            let p = &self.places[n as usize];
            inside(p.rotation.conjugate() * (local - p.translation) / p.scale)
        })
    }

    /// Calls `found` with each surface of it that the straight way from one
    /// place to another goes through, ECEF, in no order.
    pub fn crossings(&self, from: DVec3, to: DVec3, found: &mut dyn FnMut(Crossing)) {
        if !self.near(0.5 * (from + to), 0.5 * from.distance(to)) {
            return;
        }
        let (from, way) = (from - self.origin, to - from);
        if self.places.is_empty() {
            return self.shape.crossings(from, way, found);
        }
        self.tree.along(from, way, &mut |n| {
            let p = &self.places[n as usize];
            let (back, scale) = (p.rotation.as_dquat().conjugate(), p.scale.as_dvec3());
            self.shape.crossings(back * (from - p.translation.as_dvec3()) / scale, back * way / scale, found);
        });
    }

    /// Whether any of it comes closer than `radius` to the space that some
    /// points span, ECEF.
    pub fn meets(&self, points: &[DVec3], radius: f64) -> bool {
        let mut local = [DVec3::ZERO; 8];
        for (to, from) in local.iter_mut().zip(points) {
            *to = *from - self.origin;
        }
        let local = &local[..points.len()];
        if self.places.is_empty() {
            return self.shape.meets(local, radius);
        }
        let (low, high) = around(local, radius);
        self.tree.near(low, high, &mut |n| {
            let p = &self.places[n as usize];
            let (back, scale) = (p.rotation.as_dquat().conjugate(), p.scale.as_dvec3());
            let mut own = [DVec3::ZERO; 8];
            for (to, from) in own.iter_mut().zip(local) {
                *to = back * (*from - p.translation.as_dvec3()) / scale;
            }
            self.shape.meets(&own[..local.len()], radius / scale.max_element())
        })
    }
}

/// A convex piece of an aircraft.
#[derive(Clone, Copy, Debug)]
pub struct Piece {
    /// Its corners, body axes from the centre of gravity, m; `count` of
    /// them.
    pub corners: [DVec3; 4],
    pub count: usize,
    pub radius: f64,
    pub part: Part,
}

/// An aircraft as it strikes things.
#[derive(Clone, Debug, Default)]
pub struct Skeleton {
    pub pieces: Vec<Piece>,
    /// How far any of it is from the centre of gravity, m.
    pub reach: f64,
}

/// The radius about a lifting surface's plate over its chord: under half
/// of the thickness of any wing here.
const EDGE: f64 = 0.02;

/// How much of a propeller's radius its square's corners reach.
const DISC: f64 = 0.9;

impl Skeleton {
    /// The lifting surfaces strip by strip, the fuselage circle by circle,
    /// and the propeller's disc.
    pub(crate) fn of(ac: &Aircraft) -> Skeleton {
        let plates = ac.strips.iter().map(|s| {
            let radius = EDGE * s.chord;
            let (ahead, behind) = (s.chord_dir * (radius - 0.25 * s.chord), s.chord_dir * (0.75 * s.chord - radius));
            let (a, b) = (s.horseshoe.a, s.horseshoe.b);
            Piece { corners: [a + ahead, a + behind, b + behind, b + ahead], count: 4, radius, part: s.part }
        });
        let body = ac.bodies.iter().flat_map(|b| b.profile.windows(2)).map(|w| {
            let at = |c: &[f64; 4]| DVec3::new(c[0], c[1], c[2]);
            // The ends are round: they do not reach past the circles at
            // the nose and the tail by more than the radius there.
            Piece { corners: [at(&w[0]), at(&w[1]), DVec3::ZERO, DVec3::ZERO], count: 2, radius: w[0][3].min(w[1][3]), part: Part::Fuselage }
        });
        let r = &ac.rotor;
        let disc = r.present().then(|| {
            let across = r.axis.any_orthonormal_vector() * (DISC * r.radius);
            let other = r.axis.cross(across);
            Piece { corners: [r.hub + across, r.hub + other, r.hub - across, r.hub - other], count: 4, radius: 0.02, part: Part::Propeller }
        });
        let pieces: Vec<Piece> = plates.chain(body).chain(disc).collect();
        let reach = pieces.iter().flat_map(|p| p.corners[..p.count].iter().map(|c| c.length() + p.radius)).fold(0.0, f64::max);
        Skeleton { pieces, reach }
    }
}

/// How near a solid an aircraft at a start may be to count as inside it, m:
/// it settles on its wheels by less. A choice.
const SETTLE: f64 = 0.05;

/// Whether an aircraft touches a solid where it is, but for what it settles
/// by, or is inside it.
pub fn is_within(ac: &Aircraft, solid: &Arc<Solid>, s: &State) -> bool {
    solid.near(s.pos, ac.skeleton.reach) && (struck(ac, std::slice::from_ref(solid), s, s, SETTLE).is_some() || solid.holds(s.pos))
}

/// Whether the aircraft strikes one of `solids` on its way from one state to
/// the next.
pub fn strikes(ac: &Aircraft, solids: &[Arc<Solid>], from: &State, to: &State) -> bool {
    struck(ac, solids, from, to, 0.0).is_some()
}

/// What the aircraft strikes on its way from one state to the next: for
/// each part, the most of its strength that one of `solids` takes. What is
/// nearer than `beside` counts.
fn struck(ac: &Aircraft, solids: &[Arc<Solid>], from: &State, to: &State, beside: f64) -> Option<[f64; PARTS]> {
    let way = from.pos.distance(to.pos);
    let middle = 0.5 * (from.pos + to.pos);
    let mut taken = [0.0; PARTS];
    for solid in solids.iter().filter(|s| s.near(middle, 0.5 * way + ac.skeleton.reach)) {
        // The whole aircraft first: most of the time there is nothing.
        let whole = DVec3::splat(ac.skeleton.reach);
        let (low, high) = (from.pos.min(to.pos) - whole - solid.origin, from.pos.max(to.pos) + whole - solid.origin);
        let tree = if solid.places.is_empty() { &solid.shape.tree } else { &solid.tree };
        if !tree.near(low.as_vec3(), high.as_vec3(), &mut |_| true) {
            continue;
        }
        for piece in ac.skeleton.pieces.iter().filter(|p| !to.damage.gone(p.part)) {
            let share = way.max(1e-3) / solid.crush;
            if taken[piece.part as usize] >= share {
                continue;
            }
            let mut points = [DVec3::ZERO; 8];
            for (n, &corner) in piece.corners[..piece.count].iter().enumerate() {
                points[n] = from.pos + from.att * corner;
                points[piece.count + n] = to.pos + to.att * corner;
            }
            if solid.meets(&points[..2 * piece.count], piece.radius + beside) {
                taken[piece.part as usize] = share;
            }
        }
    }
    (taken != [0.0; PARTS]).then_some(taken)
}

/// `to`, the state after `from`, with what the aircraft struck on the way:
/// a part is lost that went `Solid::crush` through something, and the
/// aircraft crashes with its fuselage.
pub(crate) fn after_strikes(ac: &Aircraft, solids: &[Arc<Solid>], from: &State, to: State) -> State {
    // A wreck that has slowed down is stopped by them, and breaks no more.
    if solids.is_empty() || (from.crashed && to.vel.length() < SLOW) {
        return to;
    }
    let Some(taken) = struck(ac, solids, from, &to, 0.0) else { return to };
    let damage = Part::ALL.into_iter().filter(|&p| taken[p as usize] > 0.0).fold(to.damage, |d: Damage, p| d.struck(ac, p, taken[p as usize]));
    let crashed = to.crashed || taken[Part::Fuselage as usize] > 0.0 && damage.gone(Part::Fuselage);
    let burns = crashed && !from.crashed && to.vel.length() > crate::wreck::BURNS;
    State { damage: if burns { crate::wreck::burning(ac, &to, damage) } else { damage }, crashed, ..to }
}

/// The speed under which a wreck tears nothing more off on a solid, m/s: an
/// estimate.
const SLOW: f64 = 10.0;

/// Whether a triangle comes closer than `radius` to the convex hull of
/// some points: the distance of the hull of their differences from zero.
fn within(points: &[DVec3], triangle: &[DVec3; 3], radius: f64) -> bool {
    let farthest = |of: &[DVec3], way: DVec3| of.iter().copied().fold((f64::NEG_INFINITY, DVec3::ZERO), |best, p| if p.dot(way) > best.0 { (p.dot(way), p) } else { best }).1;
    let mut simplex = [DVec3::ZERO; 4];
    let mut count = 0;
    let mut nearest = points[0] - triangle[0];
    for _ in 0..32 {
        let distance = nearest.length_squared();
        if distance <= radius * radius || distance < 1e-18 {
            return true;
        }
        let far = farthest(points, -nearest) - farthest(triangle, nearest);
        // No difference is nearer than the plane through `far`.
        let bound = far.dot(nearest);
        if bound > 0.0 && bound * bound > radius * radius * distance {
            return false;
        }
        if distance - bound <= 1e-10 * distance {
            return false;
        }
        simplex[count] = far;
        count += 1;
        let (next, kept) = closest(&simplex, count);
        nearest = next;
        // Inside the tetrahedron: they meet.
        if kept == 0b1111 {
            return true;
        }
        let mut n = 0;
        for i in 0..count {
            if kept >> i & 1 == 1 {
                simplex[n] = simplex[i];
                n += 1;
            }
        }
        count = n;
    }
    nearest.length() <= radius
}

/// The point nearest to zero of the hull of `count` points, and which of
/// them it needs, a bit each; all four where zero is inside.
fn closest(p: &[DVec3; 4], count: usize) -> (DVec3, u8) {
    // Each face, edge and corner that a nearest point can be on, and the
    // nearest of those whose weights are all positive. Few enough to try.
    let mut best = (f64::INFINITY, DVec3::ZERO, 0u8);
    let mut take = |q: DVec3, which: u8| {
        let d = q.length_squared();
        if d < best.0 {
            best = (d, q, which);
        }
    };
    if count == 4 {
        let (a, b, c) = (p[1] - p[0], p[2] - p[0], p[3] - p[0]);
        let volume = a.dot(b.cross(c));
        if volume.abs() > 1e-15 {
            let o = -p[0];
            let (u, v, w) = (o.dot(b.cross(c)) / volume, a.dot(o.cross(c)) / volume, a.dot(b.cross(o)) / volume);
            if u >= 0.0 && v >= 0.0 && w >= 0.0 && u + v + w <= 1.0 {
                return (DVec3::ZERO, 0b1111);
            }
        }
    }
    for i in 0..count {
        take(p[i], 1 << i);
        for j in i + 1..count {
            let along = p[j] - p[i];
            let t = -p[i].dot(along) / along.length_squared().max(1e-300);
            if t > 0.0 && t < 1.0 {
                take(p[i] + along * t, 1 << i | 1 << j);
            }
            for k in j + 1..count {
                let (a, b) = (p[j] - p[i], p[k] - p[i]);
                let normal = a.cross(b);
                let area = normal.length_squared();
                if area < 1e-24 {
                    continue;
                }
                let foot = normal * (p[i].dot(normal) / area);
                let o = foot - p[i];
                let (u, v) = (o.cross(b).dot(normal) / area, a.cross(o).dot(normal) / area);
                if u > 0.0 && v > 0.0 && u + v < 1.0 {
                    take(foot, 1 << i | 1 << j | 1 << k);
                }
            }
        }
    }
    (best.1, best.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From 0 to 1, by two numbers.
    fn random(n: u32, k: u32) -> f64 {
        noise::xxh32(7, &[n, k]) as f64 / u32::MAX as f64
    }

    /// The distance between a triangle and the hull of points, by steps of
    /// a point of each toward the other over their hulls (Frank and Wolfe).
    fn sampled(points: &[DVec3], triangle: &[DVec3; 3]) -> f64 {
        let mut a = points[0];
        let mut b = triangle[0];
        for i in 0..20_000 {
            let way = b - a;
            let to = points.iter().copied().max_by(|p, q| p.dot(way).total_cmp(&q.dot(way))).unwrap();
            let t = ((b - a).dot(to - a) / (to - a).length_squared().max(1e-30)).clamp(0.0, 1.0);
            a += (to - a) * t;
            let way = a - b;
            let to = triangle.iter().copied().max_by(|p, q| p.dot(way).total_cmp(&q.dot(way))).unwrap();
            let t = ((a - b).dot(to - b) / (to - b).length_squared().max(1e-30)).clamp(0.0, 1.0);
            b += (to - b) * t;
            if i > 100 && (a - b).length() < 1e-9 {
                break;
            }
        }
        a.distance(b)
    }

    #[test]
    fn the_distance_test_agrees_with_a_slow_one() {
        let mut both = [0; 2];
        for n in 0..400 {
            let point = |k: u32, size: f64| DVec3::new(random(n, 3 * k), random(n, 3 * k + 1), random(n, 3 * k + 2)) * size - 0.5 * size;
            let off = point(20, 6.0);
            let points: Vec<DVec3> = (0..[2, 4, 8][n as usize % 3]).map(|k| point(k, 3.0)).collect();
            let triangle = [0, 1, 2].map(|k| point(10 + k, 3.0) + off);
            let distance = sampled(&points, &triangle);
            for radius in [distance - 0.02, distance + 0.02] {
                if radius <= 0.0 {
                    continue;
                }
                let near = within(&points, &triangle, radius);
                both[usize::from(near)] += 1;
                assert_eq!(near, radius > distance, "{n}: {distance} against {radius}");
            }
        }
        assert!(both[0] > 100 && both[1] > 100, "{both:?}");
    }

    #[test]
    fn the_tree_finds_what_a_search_of_all_finds() {
        let corners: Vec<Vec3> = (0..900).map(|n| {
            let at = Vec3::new(random(n / 3, 0) as f32, random(n / 3, 1) as f32, random(n / 3, 2) as f32) * 100.0;
            at + Vec3::new(random(n, 3) as f32, random(n, 4) as f32, random(n, 5) as f32) * 20.0
        }).collect();
        let indices: Vec<u32> = (0..900).collect();
        let shape = Shape::new(corners.clone(), &indices);
        let mut met = 0;
        for n in 0..500 {
            let from = DVec3::new(random(n, 10), random(n, 11), random(n, 12)) * 100.0;
            let points = [from, from + DVec3::new(random(n, 13), random(n, 14), random(n, 15)) * 20.0];
            let slow = corners.chunks_exact(3).any(|t| within(&points, &[t[0].as_dvec3(), t[1].as_dvec3(), t[2].as_dvec3()], 0.5));
            assert_eq!(shape.meets(&points, 0.5), slow, "{n}");
            met += usize::from(slow);
        }
        assert!((50..450).contains(&met), "{met}");
        // At a place, turned and doubled, the same question has the same
        // answer.
        let place = Place { translation: Vec3::new(30.0, -20.0, 5.0), rotation: Quat::from_rotation_z(0.7), scale: Vec3::splat(2.0) };
        let origin = DVec3::new(-2.7e6, -4.3e6, 3.9e6);
        let solid = Solid::new(origin, shape.clone(), vec![place], HARD).unwrap();
        for n in 0..200 {
            let from = DVec3::new(random(n, 10), random(n, 11), random(n, 12)) * 100.0;
            let points = [from, from + DVec3::splat(5.0)];
            let there = points.map(|p| origin + place.translation.as_dvec3() + place.rotation.as_dquat() * (p * 2.0));
            assert_eq!(solid.meets(&there, 1.0), shape.meets(&points, 0.5), "{n}");
        }
    }
}
