//! Outlines in a plane: areas, middles, simplifying, merging, cutting
//! into triangles.

/// A plane tangent to the WGS 84 ellipsoid at a point, metres east and
/// north of it. Latitude and longitude are turned into it by the
/// ellipsoid's radii of curvature there: across a few hundred metres
/// that is the ellipsoid to well under a millimetre, and it is used no
/// further than a block of buildings is wide.
#[derive(Clone, Copy, Debug)]
pub struct Plane {
    /// `[lat, lon]`, degrees.
    pub at: [f64; 2],
    /// Metres per degree north and east there.
    per_degree: [f64; 2],
}

impl Plane {
    pub fn new(at: [f64; 2]) -> Plane {
        let lat = at[0].to_radians();
        let north = geodesy::meridian_radius(lat).to_radians();
        let east = geodesy::normal_radius(lat).to_radians() * lat.cos();
        Plane { at, per_degree: [north, east] }
    }

    /// `[east, north]`, m.
    pub fn to_plane(&self, p: [f64; 2]) -> [f64; 2] {
        [(p[1] - self.at[1]) * self.per_degree[1], (p[0] - self.at[0]) * self.per_degree[0]]
    }

    /// `[lat, lon]`, degrees.
    pub fn from_plane(&self, p: [f64; 2]) -> [f64; 2] {
        [self.at[0] + p[1] / self.per_degree[0], self.at[1] + p[0] / self.per_degree[1]]
    }
}

/// Twice the signed area of a ring: positive anticlockwise.
pub fn signed_area2(ring: &[[f64; 2]]) -> f64 {
    let n = ring.len();
    (0..n).map(|i| {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        a[0] * b[1] - b[0] * a[1]
    }).sum()
}

/// The area of an outline less its courtyards, m².
pub fn area(rings: &[Vec<[f64; 2]>]) -> f64 {
    rings.iter().map(|r| signed_area2(r) / 2.0).sum::<f64>().abs()
}

/// The middle of an outline by area, its courtyards taken out.
pub fn centroid(rings: &[Vec<[f64; 2]>]) -> [f64; 2] {
    let (mut cx, mut cy, mut a2) = (0.0, 0.0, 0.0);
    for ring in rings {
        let n = ring.len();
        for i in 0..n {
            let (p, q) = (ring[i], ring[(i + 1) % n]);
            let cross = p[0] * q[1] - q[0] * p[1];
            cx += (p[0] + q[0]) * cross;
            cy += (p[1] + q[1]) * cross;
            a2 += cross;
        }
    }
    if a2.abs() < 1e-12 {
        // No area: the mean of the outline's corners.
        let ring = &rings[0];
        let n = ring.len() as f64;
        return [ring.iter().map(|p| p[0]).sum::<f64>() / n, ring.iter().map(|p| p[1]).sum::<f64>() / n];
    }
    [cx / (3.0 * a2), cy / (3.0 * a2)]
}

/// Whether a point is inside an outline and none of its courtyards
/// (even-odd over every ring).
pub fn contains(rings: &[Vec<[f64; 2]>], p: [f64; 2]) -> bool {
    let mut inside = false;
    for ring in rings {
        let n = ring.len();
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
                inside = !inside;
            }
        }
    }
    inside
}

fn segment_distance2(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    (p[0] - a[0] - t * dx).powi(2) + (p[1] - a[1] - t * dy).powi(2)
}

/// The least distance between two outlines, m: 0 where one holds a
/// corner of the other.
pub fn distance(a: &[Vec<[f64; 2]>], b: &[Vec<[f64; 2]>]) -> f64 {
    if contains(a, b[0][0]) || contains(b, a[0][0]) {
        return 0.0;
    }
    let one_way = |from: &[Vec<[f64; 2]>], to: &[Vec<[f64; 2]>]| {
        let mut best = f64::INFINITY;
        for p in from.iter().flatten() {
            for ring in to {
                let n = ring.len();
                for i in 0..n {
                    best = best.min(segment_distance2(*p, ring[i], ring[(i + 1) % n]));
                }
            }
        }
        best
    };
    one_way(a, b).min(one_way(b, a)).sqrt()
}

/// How far a point is from the nearest edge of an outline or its
/// courtyards, m.
pub fn depth(rings: &[Vec<[f64; 2]>], p: [f64; 2]) -> f64 {
    let edges = rings.iter().flat_map(|r| (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])));
    edges.map(|(a, b)| segment_distance2(p, a, b)).fold(f64::INFINITY, f64::min).sqrt()
}

/// A closed ring with the corners left out that lie within `tolerance`
/// of the line between those kept (Douglas and Peucker, 1973, from the
/// two corners furthest apart). None where fewer than three are left
/// or what is left has no area.
pub fn simplify(ring: &[[f64; 2]], tolerance: f64) -> Option<Vec<[f64; 2]>> {
    let n = ring.len();
    if n < 3 {
        return None;
    }
    // Two corners far apart: the first, and the one furthest from it.
    let far = (0..n).max_by(|&i, &j| {
        let d = |k: usize| (ring[k][0] - ring[0][0]).powi(2) + (ring[k][1] - ring[0][1]).powi(2);
        d(i).total_cmp(&d(j))
    })?;
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[far] = true;
    let t2 = tolerance * tolerance;
    let mut stack = vec![(0usize, far), (far, n)];
    while let Some((from, to)) = stack.pop() {
        let (a, b) = (ring[from], ring[to % n]);
        let mut worst = (0.0, 0usize);
        for k in from + 1..to {
            let d = segment_distance2(ring[k], a, b);
            if d > worst.0 {
                worst = (d, k);
            }
        }
        if worst.0 > t2 {
            keep[worst.1] = true;
            stack.push((from, worst.1));
            stack.push((worst.1, to));
        }
    }
    let kept: Vec<[f64; 2]> = ring.iter().zip(&keep).filter(|(_, k)| **k).map(|(p, _)| *p).collect();
    (kept.len() >= 3 && signed_area2(&kept).abs() > 1e-6).then_some(kept)
}

/// The rectangle of least area about a ring, anticlockwise, if every
/// point of the ring's edges is within `tolerance` of its sides and
/// every point of its sides within `tolerance` of the ring's edges (a
/// house's jogs smaller than that): a box of four corners where the
/// outline takes more. Sides are tried along each edge of the ring.
pub fn rectangle(ring: &[[f64; 2]], tolerance: f64) -> Option<Vec<[f64; 2]>> {
    let n = ring.len();
    if n <= 4 {
        return None;
    }
    let mut best: Option<(f64, Vec<[f64; 2]>)> = None;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy);
        if l < 1e-6 {
            continue;
        }
        let (u, v) = ([dx / l, dy / l], [-dy / l, dx / l]);
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in ring {
            let (s, t) = (p[0] * u[0] + p[1] * u[1], p[0] * v[0] + p[1] * v[1]);
            lo = [lo[0].min(s), lo[1].min(t)];
            hi = [hi[0].max(s), hi[1].max(t)];
        }
        let area = (hi[0] - lo[0]) * (hi[1] - lo[1]);
        if best.as_ref().is_none_or(|b| area < b.0) {
            let at = |s: f64, t: f64| [s * u[0] + t * v[0], s * u[1] + t * v[1]];
            best = Some((area, vec![at(lo[0], lo[1]), at(hi[0], lo[1]), at(hi[0], hi[1]), at(lo[0], hi[1])]));
        }
    }
    let (_, rect) = best?;
    // Both ways within the tolerance: every corner of each, and points
    // along each edge a tenth of the tolerance apart, near the other's
    // edges.
    let dense = |r: &[[f64; 2]]| -> Vec<[f64; 2]> {
        let mut out = Vec::new();
        for i in 0..r.len() {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            let steps = ((a[0] - b[0]).hypot(a[1] - b[1]) / (0.1 * tolerance)).ceil().max(1.0) as usize;
            out.extend((0..steps).map(|k| { let t = k as f64 / steps as f64; [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t] }));
        }
        out
    };
    let near = |p: [f64; 2], r: &[[f64; 2]]| (0..r.len()).map(|i| segment_distance2(p, r[i], r[(i + 1) % r.len()])).fold(f64::INFINITY, f64::min).sqrt();
    let t2 = tolerance;
    (dense(ring).iter().all(|&p| near(p, &rect) <= t2) && dense(&rect).iter().all(|&p| near(p, ring) <= t2)).then_some(rect)
}

/// Triangles that fill an outline less its courtyards: indices into its
/// rings' corners taken one ring after another.
pub fn triangulate(rings: &[Vec<[f64; 2]>]) -> Result<Vec<u32>, String> {
    let mut flat = Vec::new();
    let mut holes = Vec::new();
    for (n, ring) in rings.iter().enumerate() {
        if n > 0 {
            holes.push(flat.len() / 2);
        }
        for p in ring {
            flat.extend(p);
        }
    }
    let mut triangles = earcutr::earcut(&flat, &holes, 2).map_err(|e| format!("triangulating a roof: {e:?}"))?;
    // Each anticlockwise seen from above, so that it faces up.
    let at = |i: usize| [flat[2 * i], flat[2 * i + 1]];
    for t in triangles.chunks_mut(3) {
        if signed_area2(&[at(t[0]), at(t[1]), at(t[2])]) < 0.0 {
            t.swap(1, 2);
        }
    }
    Ok(triangles.into_iter().map(|i| i as u32).collect())
}

/// Several outlines as one, every point of it within `tolerance` of
/// them once a file has rounded it to a quarter of the tolerance
/// (`tile::quantum`): filled onto a grid of cells of an eighth of it,
/// what a cell adds being within half its diagonal; gaps up to twice the
/// tolerance closed (grown by the tolerance, eight cells, and shrunk by
/// as much), every point filled being within the tolerance of an
/// outline; and the edges of what is filled traced and simplified to
/// 0.7 of it. Outlines anticlockwise, courtyards clockwise.
pub fn merge(outlines: &[&[Vec<[f64; 2]>]], tolerance: f64) -> Vec<Vec<[f64; 2]>> {
    let cell = tolerance / 8.0;
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in outlines.iter().flat_map(|o| o.iter().flatten()) {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    // A margin of nine cells for the closing to grow into.
    let origin = [lo[0] - 9.0 * cell, lo[1] - 9.0 * cell];
    let w = ((hi[0] - origin[0]) / cell).ceil() as usize + 17;
    let h = ((hi[1] - origin[1]) / cell).ceil() as usize + 17;
    let mut grid = vec![false; w * h];
    for outline in outlines {
        // Only the rows whose middles the outline can cross.
        let (low, high) = outline.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| (l.min(p[1]), h.max(p[1])));
        let first = (((low - origin[1]) / cell - 0.5).floor().max(0.0) as usize).min(h);
        let last = (((high - origin[1]) / cell - 0.5).ceil().max(0.0) as usize + 1).min(h);
        for row in first..last {
            let y = origin[1] + (row as f64 + 0.5) * cell;
            let mut xs: Vec<f64> = Vec::new();
            for ring in outline.iter() {
                let n = ring.len();
                for i in 0..n {
                    let (a, b) = (ring[i], ring[(i + 1) % n]);
                    if (a[1] > y) != (b[1] > y) {
                        xs.push(a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                    }
                }
            }
            xs.sort_by(f64::total_cmp);
            for pair in xs.chunks(2) {
                if pair.len() < 2 {
                    continue;
                }
                let from = ((pair[0] - origin[0]) / cell - 0.5).ceil().max(0.0) as usize;
                let to = ((pair[1] - origin[0]) / cell - 0.5).floor();
                if to < 0.0 {
                    continue;
                }
                for col in from..=(to as usize).min(w - 1) {
                    grid[row * w + col] = true;
                }
            }
        }
    }
    // Closed by a disc of the tolerance: grown to every cell whose
    // middle is within it of one filled, then shrunk back from every one
    // within it of one empty. Distances by the 5-7-11 chamfer, within 2%
    // of Euclid's (Borgefors, "Distance transformations in digital
    // images", 1986), and taken a little short of the tolerance for it.
    let reach = 0.98 * 8.0 * 5.0;
    let grid = within(&grid, w, h, true, reach);
    let grid = within(&grid, w, h, false, reach).iter().map(|&near_empty| !near_empty).collect::<Vec<bool>>();
    let rings = trace(&grid, w, h);
    rings
        .into_iter()
        .filter_map(|ring| {
            let ring: Vec<[f64; 2]> = ring.into_iter().map(|(c, r)| [origin[0] + c as f64 * cell, origin[1] + r as f64 * cell]).collect();
            simplify(&ring, 0.7 * tolerance)
        })
        .collect()
}

/// Which cells are within `reach` (in fifths of a cell, the 5-7-11
/// chamfer's units) of a cell that is `value`.
fn within(grid: &[bool], w: usize, h: usize, value: bool, reach: f64) -> Vec<bool> {
    // Distances are held no higher than `FAR`, far beyond any reach
    // asked for: a distance held so is the true one or more than
    // `FAR`, since a step only adds. In 16 bits, half the memory to go
    // through. On a grid with two cells of `FAR` about it, so that
    // every cell's neighbours are there: a neighbour off the grid is
    // `FAR`, which lowers nothing, as one left out does.
    const FAR: u16 = u16::MAX - 11;
    assert!(reach < FAR as f64);
    const PAD: usize = 2;
    let pw = w + 2 * PAD;
    let mut d = vec![FAR; pw * (h + 2 * PAD)];
    for r in 0..h {
        for c in 0..w {
            if grid[r * w + c] == value {
                d[(r + PAD) * pw + c + PAD] = 0;
            }
        }
    }
    let pw = pw as isize;
    let steps: [(isize, u16); 8] = [(-1, 5), (-pw, 5), (-pw - 1, 7), (-pw + 1, 7), (-pw - 2, 11), (-pw + 2, 11), (-2 * pw - 1, 11), (-2 * pw + 1, 11)];
    for r in PAD..h + PAD {
        let row = r * pw as usize;
        for here in row + PAD..row + PAD + w {
            let mut best = d[here];
            if best == 0 {
                continue;
            }
            for (offset, cost) in steps {
                best = best.min(d[(here as isize + offset) as usize] + cost);
            }
            d[here] = best.min(FAR);
        }
    }
    for r in (PAD..h + PAD).rev() {
        let row = r * pw as usize;
        for here in (row + PAD..row + PAD + w).rev() {
            let mut best = d[here];
            if best == 0 {
                continue;
            }
            for (offset, cost) in steps {
                best = best.min(d[(here as isize - offset) as usize] + cost);
            }
            d[here] = best.min(FAR);
        }
    }
    let mut out = Vec::with_capacity(w * h);
    for r in 0..h {
        let row = (r + PAD) * pw as usize + PAD;
        out.extend(d[row..row + w].iter().map(|&v| (v as f64) <= reach));
    }
    out
}

/// The edges between filled and empty cells of a grid as closed rings
/// of grid corners `(column, row)`: filled on the left, so outlines run
/// anticlockwise and holes clockwise. Where two filled cells meet only
/// at a corner, the rings keep them apart.
pub fn trace(grid: &[bool], w: usize, h: usize) -> Vec<Vec<(i64, i64)>> {
    use std::collections::HashMap;
    let filled = |c: i64, r: i64| c >= 0 && r >= 0 && (c as usize) < w && (r as usize) < h && grid[r as usize * w + c as usize];
    // Each directed edge from its start: a filled cell's sides that face
    // an empty one, anticlockwise about the cell.
    let mut next: HashMap<(i64, i64), Vec<(i64, i64)>> = HashMap::new();
    for r in 0..h as i64 {
        for c in 0..w as i64 {
            if !filled(c, r) {
                continue;
            }
            if !filled(c, r - 1) {
                next.entry((c, r)).or_default().push((c + 1, r));
            }
            if !filled(c + 1, r) {
                next.entry((c + 1, r)).or_default().push((c + 1, r + 1));
            }
            if !filled(c, r + 1) {
                next.entry((c + 1, r + 1)).or_default().push((c, r + 1));
            }
            if !filled(c - 1, r) {
                next.entry((c, r + 1)).or_default().push((c, r));
            }
        }
    }
    let mut starts: Vec<(i64, i64)> = next.keys().copied().collect();
    starts.sort_unstable();
    let mut rings = Vec::new();
    for start in starts {
        while next.get(&start).is_some_and(|v| !v.is_empty()) {
            let mut ring = vec![start];
            let mut came = start;
            let mut at = next.get_mut(&start).unwrap().pop().unwrap();
            while at != start {
                let options = next.get_mut(&at).expect("every edge runs on");
                // At a corner two cells share, turn towards the side the
                // filled cell is on, the right, so the cells stay apart.
                let d_in = (at.0 - came.0, at.1 - came.1);
                let pick = if options.len() > 1 {
                    let right = (-d_in.1, d_in.0);
                    options.iter().position(|&o| (o.0 - at.0, o.1 - at.1) == right).unwrap_or(0)
                } else {
                    0
                };
                let to = options.swap_remove(pick);
                ring.push(at);
                came = at;
                at = to;
            }
            // Corners only where the direction changes.
            let n = ring.len();
            let corners: Vec<(i64, i64)> = (0..n)
                .filter(|&i| {
                    let (p, q, r) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
                    (q.0 - p.0, q.1 - p.1) != (r.0 - q.0, r.1 - q.1)
                })
                .map(|i| ring[i])
                .collect();
            rings.push(corners);
        }
    }
    rings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f64, y: f64, s: f64) -> Vec<[f64; 2]> {
        vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s]]
    }

    #[test]
    fn areas_middles_and_insides() {
        let rings = vec![square(0.0, 0.0, 10.0), square(2.0, 2.0, 2.0).into_iter().rev().collect()];
        assert!((area(&rings) - 96.0).abs() < 1e-9);
        assert!(contains(&rings, [1.0, 1.0]));
        assert!(!contains(&rings, [3.0, 3.0]));
        let c = centroid(&[square(0.0, 0.0, 10.0)]);
        assert!((c[0] - 5.0).abs() < 1e-9 && (c[1] - 5.0).abs() < 1e-9);
        assert!((distance(&[square(0.0, 0.0, 1.0)], &[square(3.0, 0.0, 1.0)]) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn simplifying_keeps_corners() {
        let ring = vec![[0.0, 0.0], [5.0, 0.01], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        assert_eq!(simplify(&ring, 0.1).unwrap().len(), 4);
        assert!(simplify(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]], 0.1).is_none());
    }

    #[test]
    fn two_houses_a_metre_apart_merge_and_a_yard_stays() {
        let a = vec![square(0.0, 0.0, 10.0)];
        let b = vec![square(11.0, 0.0, 10.0)];
        let merged = merge(&[&a, &b], 4.0);
        assert_eq!(merged.len(), 1);
        assert!((area(&merged) - 210.0).abs() < 40.0, "{}", area(&merged));
        // A block of houses about a yard of 20 m.
        let ring: Vec<Vec<[f64; 2]>> = vec![square(0.0, 0.0, 40.0), square(10.0, 10.0, 20.0).into_iter().rev().collect()];
        let merged = merge(&[&ring], 4.0);
        assert_eq!(merged.len(), 2);
        assert!(signed_area2(&merged[0]) * signed_area2(&merged[1]) < 0.0);
        assert!((area(&merged) - 1200.0).abs() < 120.0, "{}", area(&merged));
        let triangles = triangulate(&merged).unwrap();
        assert_eq!(triangles.len() % 3, 0);
    }
}
