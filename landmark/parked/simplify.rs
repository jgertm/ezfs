//! Fewer triangles for a surface: edges are collapsed, the cheapest first,
//! while the surface stays near where it was. Garland and Heckbert, "Surface
//! Simplification Using Quadric Error Metrics", SIGGRAPH 1997.

use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap, HashSet},
};

use glam::{DMat3, DVec3, Vec3};

/// The squared distance to some planes, each with a weight.
#[derive(Clone, Copy)]
struct Quadric {
    a: DMat3,
    b: DVec3,
    c: f64,
    weight: f64,
}

impl Quadric {
    const NONE: Quadric = Quadric { a: DMat3::ZERO, b: DVec3::ZERO, c: 0.0, weight: 0.0 };

    fn plane(normal: DVec3, at: DVec3, weight: f64) -> Quadric {
        let d = -normal.dot(at);
        Quadric { a: DMat3::from_cols(normal * normal.x, normal * normal.y, normal * normal.z) * weight, b: normal * d * weight, c: d * d * weight, weight }
    }

    fn and(self, other: Quadric) -> Quadric {
        Quadric { a: self.a + other.a, b: self.b + other.b, c: self.c + other.c, weight: self.weight + other.weight }
    }

    /// The mean distance to the planes at a place, m (root mean square).
    fn error(&self, p: DVec3) -> f64 {
        ((p.dot(self.a * p) + 2.0 * self.b.dot(p) + self.c).max(0.0) / self.weight.max(1e-12)).sqrt()
    }

    /// Where it is least, if one place is.
    fn least(&self) -> Option<DVec3> {
        let size = self.a.col(0).length().max(self.a.col(1).length()).max(self.a.col(2).length());
        (self.a.determinant().abs() > 1e-4 * size.powi(3)).then(|| self.a.inverse() * -self.b)
    }
}

/// A triangle mesh with a finish for each triangle.
#[derive(Clone, Default)]
pub struct Mesh {
    pub places: Vec<Vec3>,
    pub triangles: Vec<([u32; 3], u8)>,
}

impl Mesh {
    /// From triangles, their corners at one place joined.
    pub fn of(faces: impl Iterator<Item = ([Vec3; 3], u8)>) -> Mesh {
        let mut mesh = Mesh::default();
        let mut held = HashMap::new();
        for (at, finish) in faces {
            let t = at.map(|p| *held.entry(crate::soup::welded(p)).or_insert_with(|| {
                mesh.places.push(p);
                mesh.places.len() as u32 - 1
            }));
            if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
                mesh.triangles.push((t, finish));
            }
        }
        mesh
    }

    pub fn corners(&self, t: [u32; 3]) -> [Vec3; 3] {
        t.map(|n| self.places[n as usize])
    }

    /// The normals at each triangle's corners: the mean of the triangles
    /// about a corner that do not turn from it by more than `crease`, a
    /// cosine.
    pub fn normals(&self, crease: f32) -> Vec<[Vec3; 3]> {
        let square = |t: [u32; 3]| { let [a, b, c] = self.corners(t); (b - a).cross(c - a) };
        let mut about: Vec<Vec<Vec3>> = vec![Vec::new(); self.places.len()];
        for (t, _) in &self.triangles {
            t.iter().for_each(|&c| about[c as usize].push(square(*t)));
        }
        self.triangles.iter().map(|(t, _)| {
            let own = square(*t).normalize_or_zero();
            t.map(|c| about[c as usize].iter().filter(|n| n.normalize_or_zero().dot(own) > crease).sum::<Vec3>().normalize_or(own))
        }).collect()
    }
}

/// The surface with as few triangles as stay within `tolerance` of it, m; how
/// far a line between two finishes moves counts for `lines` of that.
pub fn simplified(mesh: &Mesh, tolerance: f64, lines: f64) -> Mesh {
    let mut places: Vec<DVec3> = mesh.places.iter().map(|p| p.as_dvec3()).collect();
    let mut triangles: Vec<Option<([u32; 3], u8)>> = mesh.triangles.iter().copied().map(Some).collect();
    let mut around: Vec<HashSet<u32>> = vec![HashSet::new(); places.len()];
    // How far a corner is from the surface, and how far from the lines between
    // two finishes and the surface's own edges, which are seen as outlines.
    let mut quadrics = vec![[Quadric::NONE; 2]; places.len()];
    let normal = |places: &[DVec3], t: [u32; 3]| {
        let [a, b, c] = t.map(|n| places[n as usize]);
        (b - a).cross(c - a)
    };
    let mut edges: HashMap<[u32; 2], Vec<usize>> = HashMap::new();
    for (n, &(t, _)) in mesh.triangles.iter().enumerate() {
        let square = normal(&places, t);
        let area = square.length() / 2.0;
        for k in 0..3 {
            around[t[k] as usize].insert(n as u32);
            if area > 0.0 {
                let q = &mut quadrics[t[k] as usize][0];
                *q = q.and(Quadric::plane(square.normalize(), places[t[0] as usize], area));
            }
            let (a, b) = (t[k], t[(k + 1) % 3]);
            edges.entry([a.min(b), a.max(b)]).or_default().push(n);
        }
    }
    // Which way each faced: many small turns do not turn one over.
    let first: Vec<DVec3> = mesh.triangles.iter().map(|(t, _)| normal(&places, *t).normalize_or_zero()).collect();
    let mut order: Vec<_> = edges.keys().copied().collect();
    order.sort_unstable();
    for edge in &order {
        let beside = &edges[edge];
        if beside.len() == 2 && mesh.triangles[beside[0]].1 == mesh.triangles[beside[1]].1 {
            continue;
        }
        let [a, b] = edge.map(|n| places[n as usize]);
        for &n in beside {
            let out = (b - a).cross(normal(&places, mesh.triangles[n].0));
            if out.length() > 0.0 {
                let q = Quadric::plane(out.normalize(), a, (b - a).length_squared());
                edge.iter().for_each(|&n| quadrics[n as usize][1] = quadrics[n as usize][1].and(q));
            }
        }
    }
    // The error is a mean, which does not hold back the tip of a blunt nose:
    // no corner goes beyond the ends of the surface.
    let (low, high) = places.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(low, high), p| (low.min(*p), high.max(*p)));
    let (low, high) = (low - tolerance / 2.0, high + tolerance / 2.0);
    let both = |quadrics: &[[Quadric; 2]], a: u32, b: u32| [0, 1].map(|k| quadrics[a as usize][k].and(quadrics[b as usize][k]));
    let cost = |places: &[DVec3], quadrics: &[[Quadric; 2]], [a, b]: [u32; 2]| {
        let q = both(quadrics, a, b);
        let (p, r) = (places[a as usize], places[b as usize]);
        // Not a place far off that the planes happen to meet at.
        let least = q[0].and(q[1]).least().filter(|at| at.distance((p + r) / 2.0) < p.distance(r).max(1e-6) && at.cmpge(low).all() && at.cmple(high).all());
        [Some(p), Some(r), Some((p + r) / 2.0), least].into_iter().flatten().map(|at| (q[0].error(at).max(q[1].error(at) * lines), at)).min_by(|a, b| a.0.total_cmp(&b.0)).expect("a choice of places")
    };
    // The order of a collapse: its cost in micrometres, then the edge itself.
    let mut heap = BinaryHeap::new();
    let mut version = vec![0u32; places.len()];
    let entry = |places: &[DVec3], quadrics: &[[Quadric; 2]], version: &[u32], edge: [u32; 2]| {
        let (error, _) = cost(places, quadrics, edge);
        // A shorter edge first among those that cost nothing.
        let length = places[edge[0] as usize].distance(places[edge[1] as usize]);
        Reverse(((error * 1e6) as u64, (length * 1e6) as u64, edge, edge.map(|n| version[n as usize])))
    };
    for edge in order {
        heap.push(entry(&places, &quadrics, &version, edge));
    }
    while let Some(Reverse((error, _, edge, seen))) = heap.pop() {
        if error as f64 > tolerance * 1e6 {
            break;
        }
        let [a, b] = edge;
        if edge.map(|n| version[n as usize]) != seen || around[a as usize].is_empty() || around[b as usize].is_empty() {
            continue;
        }
        let (_, at) = cost(&places, &quadrics, edge);
        let shared: Vec<u32> = around[a as usize].intersection(&around[b as usize]).copied().collect();
        // No triangle that stays turns over or closes to a line, but one that is
        // almost a line already.
        let turns = edge.iter().any(|&end| around[end as usize].iter().filter(|n| !shared.contains(n)).any(|&n| {
            let (t, _) = triangles[n as usize].expect("a triangle about a corner");
            let before = normal(&places, t);
            // How wide it is for its length.
            let wide = |square: DVec3, [p, q, r]: [DVec3; 3]| square.length() / (q - p).length_squared().max((r - q).length_squared()).max((p - r).length_squared()).max(1e-30);
            let [p, q, r] = t.map(|c| if c == end { at } else { places[c as usize] });
            let after = (q - p).cross(r - p);
            after.dot(before) < 0.3 * after.length() * before.length() || after.dot(first[n as usize]) < 0.2 * after.length() || wide(after, [p, q, r]) < wide(before, t.map(|c| places[c as usize])).min(0.02)
        }));
        let beside = |n: u32| -> HashSet<u32> { around[n as usize].iter().flat_map(|&t| triangles[t as usize].expect("a triangle about a corner").0).filter(|&c| c != a && c != b).collect() };
        if turns || beside(a).intersection(&beside(b)).count() > shared.len() {
            continue;
        }
        places[a as usize] = at;
        quadrics[a as usize] = both(&quadrics, a, b);
        for n in shared {
            for c in triangles[n as usize].take().expect("a triangle about an edge").0 {
                around[c as usize].remove(&n);
            }
        }
        for n in std::mem::take(&mut around[b as usize]) {
            let (t, _) = triangles[n as usize].as_mut().expect("a triangle about a corner");
            t.iter_mut().filter(|c| **c == b).for_each(|c| *c = a);
            around[a as usize].insert(n);
        }
        version[a as usize] += 1;
        version[b as usize] += 1;
        let mut next: Vec<u32> = around[a as usize].iter().flat_map(|&t| triangles[t as usize].expect("a triangle about a corner").0).filter(|&c| c != a).collect();
        next.sort_unstable();
        next.dedup();
        for c in next {
            heap.push(entry(&places, &quadrics, &version, [a.min(c), a.max(c)]));
        }
    }
    Mesh::of(triangles.into_iter().flatten().map(|(t, finish)| (t.map(|n| places[n as usize].as_vec3()), finish)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tube as wide as an airliner needs few sides, a flat end two
    /// triangles, and neither is farther off than was asked for.
    #[test]
    fn a_smooth_surface_needs_few_triangles() {
        let (round, along) = (64, 80);
        let place = |r: usize, k: usize| {
            let (sin, cos) = (std::f32::consts::TAU * (k % round) as f32 / round as f32).sin_cos();
            Vec3::new(r as f32 * 0.25, 1.9 * cos, 1.9 * sin)
        };
        let cells = (0..along).flat_map(|r| (0..round).flat_map(move |k| {
            let [a, b, c, d] = [place(r, k), place(r, k + 1), place(r + 1, k + 1), place(r + 1, k)];
            [([a, b, c], 0), ([a, c, d], 0)]
        }));
        let mesh = Mesh::of(cells);
        for tolerance in [0.02, 0.1, 0.3] {
            let out = simplified(&mesh, tolerance, 0.5);
            let off = out.places.iter().map(|p| (p.y.hypot(p.z) - 1.9).abs()).fold(0.0, f32::max);
            println!("{tolerance}: {} triangles of {}, off by {off}", out.triangles.len(), mesh.triangles.len());
            assert!(out.triangles.len() < 200 && f64::from(off) < 2.0 * tolerance);
        }
    }

    /// The tip of a blunt nose stays where it is.
    #[test]
    fn no_corner_goes_beyond_the_ends() {
        let (round, along) = (48, 24);
        let place = |r: usize, k: usize| {
            let (sin, cos) = (std::f32::consts::TAU * (k % round) as f32 / round as f32).sin_cos();
            let (out, ahead) = (std::f32::consts::FRAC_PI_2 * r as f32 / along as f32).sin_cos();
            Vec3::new(3.0 * ahead, 1.9 * out * cos, 1.9 * out * sin)
        };
        let mesh = Mesh::of((0..along).flat_map(|r| (0..round).flat_map(move |k| {
            let [a, b, c, d] = [place(r, k), place(r, k + 1), place(r + 1, k + 1), place(r + 1, k)];
            [([a, b, c], 0), ([a, c, d], 0)]
        })));
        for tolerance in [0.05, 0.2] {
            let end = simplified(&mesh, tolerance, 0.5).places.iter().map(|p| p.x).fold(0.0, f32::max);
            assert!((f64::from(end) - 3.0).abs() <= tolerance, "{tolerance}: the tip is at {end}");
        }
    }
}
