//! A hipped roof over an outline of any shape, courtyards and all: a
//! slope from every wall, each as steep, meeting in hips, valleys and
//! ridges, or cut off level at a height.
//!
//! The eaves move inwards at one speed; where an edge has shrunk to
//! nothing, or a corner that turns inwards has met the edge across from
//! it, what is left goes on as fewer edges or as two rings (the straight
//! skeleton: Aichholzer, Aurenhammer, Alberts and Gärtner, "A novel type
//! of skeleton for polygons", Journal of Universal Computer Science
//! 1(12), 1995, 752 to 761). What each edge has swept is its slope.

use crate::shape;

/// A corner on its way in: where it is, and how far in the eaves were.
type Point = [f64; 3];

/// The roof of an outline: its slopes and its level top, if it has one,
/// each a polygon seen from above, anticlockwise, `[east, north, in]`,
/// `in` the distance from the eaves, m.
#[derive(Clone, Debug, Default)]
pub struct Hip {
    pub slopes: Vec<Vec<Point>>,
    /// The level top's rings: an outline, then its openings, for each.
    pub tops: Vec<Vec<Vec<[f64; 2]>>>,
    /// How far in the roof goes, m: to its highest ridge, or its top.
    pub reach: f64,
}

/// An edge of the eaves, or of a ring they have become.
#[derive(Clone)]
struct Edge {
    /// The unit normal, inwards, and how fast it moves.
    normal: [f64; 2],
    speed: f64,
    /// The way of the corners at its start and its end so far.
    start: Vec<Point>,
    end: Vec<Point>,
}

fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// The corner `edges[i]` starts at, at `t`: its place and its velocity.
fn corner(ring: &[Edge], i: usize, t: f64) -> ([f64; 2], [f64; 2]) {
    let (a, b) = (&ring[(i + ring.len() - 1) % ring.len()], &ring[i]);
    let det = a.normal[0] * b.normal[1] - a.normal[1] * b.normal[0];
    let v = if det.abs() < 1e-9 {
        b.normal.map(|n| n * b.speed)
    } else {
        [(a.speed * b.normal[1] - b.speed * a.normal[1]) / det, (b.speed * a.normal[0] - a.speed * b.normal[0]) / det]
    };
    let p = b.start[b.start.len() - 1];
    ([p[0] + v[0] * (t - p[2]), p[1] + v[1] * (t - p[2])], v)
}

enum Event {
    /// An edge of a ring has shrunk to nothing.
    Shrunk(usize, usize),
    /// A ring's corner has met a ring's edge.
    Met([usize; 2], [usize; 2]),
}

impl Hip {
    fn close(&mut self, edge: Edge) {
        let mut face: Vec<Point> = Vec::with_capacity(edge.start.len() + edge.end.len());
        for p in edge.end.iter().chain(edge.start.iter().rev()) {
            if face.last().is_none_or(|q| (p[0] - q[0]).hypot(p[1] - q[1]) > 1e-6) {
                face.push(*p);
            }
            self.reach = self.reach.max(p[2]);
        }
        if face.len() >= 3 {
            self.slopes.push(face);
        }
    }

    /// Takes out the ridges a ring has folded onto: two edges beside each
    /// other that face each other. The shorter is done; the longer goes
    /// on from where it ended. A ring of two edges is done.
    fn fold(&mut self, ring: &mut Vec<Edge>, t: f64) {
        loop {
            let n = ring.len();
            if n < 3 {
                for edge in ring.drain(..) {
                    self.close(edge);
                }
                return;
            }
            let Some(i) = (0..n).find(|&i| dot(ring[(i + n - 1) % n].normal, ring[i].normal) < -1.0 + 1e-6) else { return };
            let before = (i + n - 1) % n;
            let (from, _) = corner(ring, before, t);
            let (to, _) = corner(ring, (i + 1) % n, t);
            let p = ring[i].start[ring[i].start.len() - 1];
            let far = |q: [f64; 2]| (q[0] - p[0]).hypot(q[1] - p[1]);
            let gone = if far(to) < far(from) {
                let to = [to[0], to[1], t];
                ring[before].end.push(to);
                ring[i].end.push(to);
                ring[(i + 1) % n].start.push(to);
                i
            } else {
                let from = [from[0], from[1], t];
                ring[i].start.push(from);
                ring[before].start.push(from);
                ring[(before + n - 1) % n].end.push(from);
                before
            };
            let edge = ring.remove(gone);
            self.close(edge);
        }
    }
}

/// The roof over `rings`, an outline anticlockwise and its courtyards
/// clockwise, level from `most` metres in. None where the arithmetic
/// does not give a roof that covers the outline once.
pub fn hip(rings: &[Vec<[f64; 2]>], most: f64) -> Option<Hip> {
    let mut roof = Hip::default();
    let mut live: Vec<Vec<Edge>> = Vec::new();
    let mut count = 0u32;
    for ring in rings {
        let n = ring.len();
        let mut edges: Vec<Edge> = Vec::with_capacity(n);
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            let l = (b[0] - a[0]).hypot(b[1] - a[1]);
            if l < 1e-3 {
                return None;
            }
            let normal = [-(b[1] - a[1]) / l, (b[0] - a[0]) / l];
            // A little apart in speed, so that no two things happen at
            // once: square buildings would have most of them do.
            count += 1;
            let along = edges.last().filter(|e: &&Edge| dot(e.normal, normal) > 0.999).map(|e| e.speed);
            let speed = along.unwrap_or(1.0 + 1e-4 * ((count as f64 * 0.618_033_988_75).fract() - 0.5));
            edges.push(Edge { normal, speed, start: vec![[a[0], a[1], 0.0]], end: vec![[b[0], b[1], 0.0]] });
        }
        live.push(edges);
    }
    let mut now = 0.0;
    for _ in 0..8 * count + 8 {
        live.retain(|r| !r.is_empty());
        // The next thing to happen before the top.
        let mut next: (f64, Option<Event>) = (most, None);
        let corners: Vec<Vec<([f64; 2], [f64; 2])>> = live.iter().map(|r| (0..r.len()).map(|i| corner(r, i, now)).collect()).collect();
        for (r, ring) in live.iter().enumerate() {
            let n = ring.len();
            for i in 0..n {
                let ((p, u), (q, w)) = (corners[r][i], corners[r][(i + 1) % n]);
                let along = [ring[i].normal[1], -ring[i].normal[0]];
                let length = dot([q[0] - p[0], q[1] - p[1]], along);
                let rate = dot([w[0] - u[0], w[1] - u[1]], along);
                if rate < -1e-12 {
                    let t = now + length.max(0.0) / -rate;
                    if t < next.0 {
                        next = (t, Some(Event::Shrunk(r, i)));
                    }
                }
            }
        }
        for (r, ring) in live.iter().enumerate() {
            let n = ring.len();
            for i in 0..n {
                let before = (i + n - 1) % n;
                let (a, b) = (ring[before].normal, ring[i].normal);
                // Only a corner that turns inwards meets an edge first.
                if a[0] * b[1] - a[1] * b[0] >= -1e-9 {
                    continue;
                }
                let (p, v) = corners[r][i];
                for (s, other) in live.iter().enumerate() {
                    let m = other.len();
                    for j in 0..m {
                        if s == r && (j == i || j == before) {
                            continue;
                        }
                        let e = &other[j];
                        let (from, u) = corners[s][j];
                        let gap = dot([p[0] - from[0], p[1] - from[1]], e.normal);
                        let rate = dot(v, e.normal) - e.speed;
                        if rate > -1e-12 || gap < -1e-6 {
                            continue;
                        }
                        let dt = gap.max(0.0) / -rate;
                        if now + dt >= next.0 {
                            continue;
                        }
                        let (to, w) = corners[s][(j + 1) % m];
                        let at = |p: [f64; 2], v: [f64; 2]| [p[0] + v[0] * dt, p[1] + v[1] * dt];
                        let (hit, from, to) = (at(p, v), at(from, u), at(to, w));
                        let along = [e.normal[1], -e.normal[0]];
                        let place = |q: [f64; 2]| dot([q[0] - from[0], q[1] - from[1]], along);
                        if place(hit) > -1e-6 && place(hit) < place(to) + 1e-6 {
                            next = (now + dt, Some(Event::Met([r, i], [s, j])));
                        }
                    }
                }
            }
        }
        let (t, event) = next;
        now = t;
        match event {
            None => {
                // The level top.
                let mut left: Vec<Vec<[f64; 2]>> = Vec::new();
                for ring in live.drain(..) {
                    let at: Vec<[f64; 2]> = (0..ring.len()).map(|i| corner(&ring, i, t).0).collect();
                    let n = at.len();
                    for (i, mut edge) in ring.into_iter().enumerate() {
                        edge.start.push([at[i][0], at[i][1], t]);
                        edge.end.push([at[(i + 1) % n][0], at[(i + 1) % n][1], t]);
                        roof.close(edge);
                    }
                    left.push(at);
                }
                let (outer, inner): (Vec<_>, Vec<_>) = left.into_iter().partition(|r| shape::signed_area2(r) > 0.0);
                roof.tops = outer.into_iter().map(|o| vec![o]).collect();
                for hole in inner {
                    let top = roof.tops.iter_mut().find(|t| shape::contains(&t[..1], hole[0]))?;
                    top.push(hole);
                }
                break;
            }
            Some(Event::Shrunk(r, i)) => {
                let ring = &mut live[r];
                let n = ring.len();
                let (p, _) = corner(ring, i, t);
                let p = [p[0], p[1], t];
                ring[(i + n - 1) % n].end.push(p);
                ring[(i + 1) % n].start.push(p);
                ring[i].start.push(p);
                ring[i].end.push(p);
                let edge = ring.remove(i);
                roof.close(edge);
                roof.fold(&mut live[r], t);
            }
            Some(Event::Met([r, i], [s, j])) => {
                let (p, _) = corner(&live[r], i, t);
                let p = [p[0], p[1], t];
                let n = live[r].len();
                live[r][(i + n - 1) % n].end.push(p);
                live[r][i].start.push(p);
                let m = live[s].len();
                let (from, to) = (corner(&live[s], j, t).0, corner(&live[s], (j + 1) % m, t).0);
                let (from, to) = ([from[0], from[1], t], [to[0], to[1], t]);
                live[s][(j + m - 1) % m].end.push(from);
                live[s][(j + 1) % m].start.push(to);
                let mut done = live[s][j].clone();
                let first = Edge { start: vec![from], end: vec![p], ..done.clone() };
                let second = Edge { start: vec![p], end: vec![to], ..done.clone() };
                done.start.push(from);
                done.end.push(to);
                done.end.push(p);
                roof.close(done);
                if r == s {
                    let ring = std::mem::take(&mut live[r]);
                    let run = |from: usize, to: usize| -> Vec<Edge> { (0..(to + n - from) % n).map(|k| ring[(from + k) % n].clone()).collect() };
                    let mut one = run(i, j);
                    one.push(first);
                    let mut two = vec![second];
                    two.extend(run((j + 1) % n, i));
                    roof.fold(&mut one, t);
                    roof.fold(&mut two, t);
                    live[r] = one;
                    live.push(two);
                } else {
                    let mut joined = vec![second];
                    let (mine, theirs) = (std::mem::take(&mut live[r]), std::mem::take(&mut live[s]));
                    joined.extend((1..m).map(|k| theirs[(j + k) % m].clone()));
                    joined.push(first);
                    joined.extend((0..n).map(|k| mine[(i + k) % n].clone()));
                    roof.fold(&mut joined, t);
                    live[r] = joined;
                }
            }
        }
        if live.iter().all(|r| r.is_empty()) {
            break;
        }
    }
    // Each piece of ground under one piece of roof.
    let plan = |face: &[Point]| shape::signed_area2(&face.iter().map(|p| [p[0], p[1]]).collect::<Vec<_>>()) / 2.0;
    let slopes: Vec<f64> = roof.slopes.iter().map(|f| plan(f)).collect();
    let covered = slopes.iter().sum::<f64>() + roof.tops.iter().map(|t| shape::area(t)).sum::<f64>();
    let ground = shape::area(rings);
    (slopes.iter().all(|&a| a > -1e-3 * ground) && (covered - ground).abs() < 1e-3 * ground).then_some(roof)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turned(ring: &[[f64; 2]], angle: f64) -> Vec<[f64; 2]> {
        ring.iter().map(|p| [p[0] * angle.cos() - p[1] * angle.sin(), p[0] * angle.sin() + p[1] * angle.cos()]).collect()
    }

    /// The roof's height, as distance in, over a point.
    fn over(roof: &Hip, p: [f64; 2]) -> Option<f64> {
        for face in &roof.slopes {
            let flat: Vec<[f64; 2]> = face.iter().map(|q| [q[0], q[1]]).collect();
            if shape::contains(&[flat.clone()], p) {
                // The plane through the lowest level edge and the face's highest point.
                let high = *face.iter().max_by(|a, b| a[2].total_cmp(&b[2])).unwrap();
                let level = |(a, b): &(Point, Point)| (a[2] - b[2]).abs() < 1e-9 && a[2] < high[2] && (a[0] - b[0]).hypot(a[1] - b[1]) > 1e-3;
                let (a, b) = (0..face.len()).map(|i| (face[i], face[(i + 1) % face.len()])).filter(level).min_by(|a, b| a.0[2].total_cmp(&b.0[2]))?;
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let l = dx.hypot(dy);
                return Some(a[2] + ((p[0] - a[0]) * -dy + (p[1] - a[1]) * dx).abs() / l);
            }
        }
        roof.tops.iter().any(|t| shape::contains(t, p)).then_some(roof.reach)
    }

    #[test]
    fn a_rectangle_has_its_ridge() {
        let ring = vec![[0.0, 0.0], [30.0, 0.0], [30.0, 10.0], [0.0, 10.0]];
        for angle in [0.0, 0.3, 2.0] {
            let roof = hip(&[turned(&ring, angle)], 100.0).unwrap();
            assert!((roof.reach - 5.0).abs() < 1e-2, "{}", roof.reach);
            assert_eq!(roof.slopes.len(), 4);
            assert!(roof.tops.is_empty());
        }
    }

    #[test]
    fn a_cut_roof_is_level() {
        let ring = vec![[0.0, 0.0], [30.0, 0.0], [30.0, 10.0], [0.0, 10.0]];
        let roof = hip(&[ring], 2.0).unwrap();
        assert!((shape::area(&roof.tops[0]) - 26.0 * 6.0).abs() < 1e-1);
    }

    /// Crosses, combs, courtyards: every point under a slope whose height
    /// is the distance to the nearest wall, except past a corner that
    /// turns inwards, where the slopes go on in their planes.
    #[test]
    fn buildings_with_wings_and_courts() {
        let cross = vec![[10.0, 0.0], [20.0, 0.0], [20.0, 10.0], [32.0, 10.0], [32.0, 18.0], [20.0, 18.0], [20.0, 50.0], [10.0, 50.0], [10.0, 18.0], [-2.0, 18.0], [-2.0, 10.0], [10.0, 10.0]];
        let comb = vec![[0.0, 0.0], [50.0, 0.0], [50.0, 30.0], [40.0, 30.0], [40.0, 10.0], [30.0, 10.0], [30.0, 30.0], [20.0, 30.0], [20.0, 10.0], [10.0, 10.0], [10.0, 30.0], [0.0, 30.0]];
        let mut court = vec![[10.0, 10.0], [50.0, 10.0], [50.0, 30.0], [10.0, 30.0]];
        court.reverse();
        let mut second = vec![[60.0, 12.0], [75.0, 12.0], [75.0, 28.0], [60.0, 28.0]];
        second.reverse();
        let palace = vec![[0.0, 0.0], [87.0, 0.0], [87.0, 40.0], [0.0, 40.0]];
        for rings in [vec![cross], vec![comb], vec![palace, court, second]] {
            for angle in [0.0, 0.2, 1.1, 2.9] {
                let rings: Vec<Vec<[f64; 2]>> = rings.iter().map(|r| turned(r, angle)).collect();
                for most in [100.0, 3.0] {
                    let roof = hip(&rings, most).unwrap_or_else(|| panic!("no roof at {angle}, {most}"));
                    assert!(roof.reach <= 6.1, "{}", roof.reach);
                    let mut seen = 0;
                    for k in 0..4000 {
                        let p = turned(&[[(k as f64 * 0.7549).fract() * 90.0 - 2.0, (k as f64 * 0.5698).fract() * 50.0]], angle)[0];
                        if !shape::contains(&rings, p) {
                            continue;
                        }
                        let (Some(height), near) = (over(&roof, p), shape::depth(&rings, p).min(most)) else { continue };
                        seen += 1;
                        assert!(height < near + 0.02 && height > near / 1.5, "{height} over {p:?}, {near} from a wall");
                    }
                    assert!(seen > 500);
                }
            }
        }
    }
}
