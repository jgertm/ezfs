//! A building as a stack of terraces: its roof returns in square cells of
//! a frame along its walls, the cells grown into roofs of like height, and
//! each roof an outline that stands on the roof below it.
use glam::{DVec2, DVec3};
use landmark::airport::{area, borders, simplified};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const NONE: usize = usize::MAX;

/// What a building is measured at.
pub struct Scale {
    /// A cell's side, m.
    pub cell: f64,
    /// The greatest step between neighbouring cells of one roof, m.
    pub step: f64,
    /// The smallest roof, m². A smaller one joins its neighbour.
    pub least: f64,
    /// The smallest part of a roof more than a cell from its edges, m². A
    /// strip without one is the returns of a wall and joins its neighbour.
    pub core: f64,
    /// How far a wall may be from the cells' edges, m.
    pub tolerance: f64,
}

#[derive(Clone, Copy)]
pub struct Frame {
    pub origin: DVec2,
    pub along: DVec2,
}
impl Frame {
    pub fn of(&self, p: DVec2) -> DVec2 {
        let d = p - self.origin;
        DVec2::new(d.dot(self.along), self.along.perp_dot(d))
    }
    pub fn at(&self, q: DVec2) -> DVec2 {
        self.origin + self.along * q.x + self.along.perp() * q.y
    }
}

/// One roof. Rings are in the frame, the outline first, anticlockwise.
pub struct Terrace {
    pub rings: Vec<Vec<DVec2>>,
    pub bottom: f64,
    /// The least height of its own surface, at the eaves of a gable.
    pub low: f64,
    /// The height at the ridge, or of the whole roof.
    pub top: f64,
    /// The axis across the ridge (0 along the frame, 1 across it), where
    /// the ridge is on it, and the change of height for each metre away.
    pub gable: Option<(usize, f64, f64)>,
    /// The area of the roof itself, m².
    pub area: f64,
}
impl Terrace {
    pub fn height(&self, q: DVec2) -> f64 {
        self.gable.map_or(self.top, |(axis, ridge, slope)| self.top + slope * (q[axis] - ridge).abs())
    }
    /// The shell `landmark/roofs` draws.
    pub fn shell(&self, frame: &Frame, wall: u8, cap: u8) -> Value {
        let ring = |z: &dyn Fn(DVec2) -> f64| {
            self.rings.iter().map(|r| r.iter().map(|&q| frame.at(q).extend(z(q)).to_array()).collect::<Vec<_>>()).collect::<Vec<_>>()
        };
        let fold = self.gable.map(|(axis, ridge, slope)| {
            let normal = if axis == 0 { frame.along } else { frame.along.perp() };
            [normal.x, normal.y, normal.dot(frame.origin) + ridge, slope]
        });
        json!({"lower": ring(&|_| self.bottom), "upper": ring(&|q| self.height(q)), "wall": wall, "cap": cap, "fold": fold, "outline_tolerance_limit": 0.5})
    }
}

fn median(values: &mut [f64]) -> f64 {
    let n = values.len() / 2;
    *values.select_nth_unstable_by(n, f64::total_cmp).1
}

struct Cells {
    lo: DVec2,
    cell: f64,
    columns: usize,
    rows: usize,
}
impl Cells {
    fn middle(&self, n: usize) -> DVec2 {
        self.lo + DVec2::new((n % self.columns) as f64 + 0.5, (n / self.columns) as f64 + 0.5) * self.cell
    }
    fn beside(&self, n: usize) -> impl Iterator<Item = usize> + use<> {
        let (c, r, columns) = (n % self.columns, n / self.columns, self.columns);
        [(c > 0).then(|| n - 1), (c + 1 < columns).then(|| n + 1), (r > 0).then(|| n - columns), (r + 1 < self.rows).then(|| n + columns)].into_iter().flatten()
    }
}

/// Edges that run nearly along or across the frame, made to: each at the
/// mean of its ends, a corner where an edge along meets one across.
fn squared(ring: &[DVec2], tolerance: f64) -> Vec<DVec2> {
    let n = ring.len();
    let run = |i: usize| {
        let d = ring[(i + 1) % n] - ring[i];
        if d.y.abs() < 0.3 * d.x.abs() { Some(1) } else if d.x.abs() < 0.3 * d.y.abs() { Some(0) } else { None }
    };
    let Some(first) = (0..n).find(|&i| run(i) != run((i + n - 1) % n) || run(i).is_none()) else { return ring.to_vec() };
    // Edges that follow each other the same way within the tolerance are one.
    let mut edges: Vec<(Option<usize>, f64, f64, usize)> = Vec::new();
    for k in 0..n {
        let i = (first + k) % n;
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let way = run(i);
        let (at, length) = way.map_or((0., 0.), |axis| ((a[axis] + b[axis]) / 2., a.distance(b)));
        match edges.last_mut() {
            Some(last) if way.is_some() && last.0 == way && (last.1 - at).abs() < 2. * tolerance => {
                last.1 = (last.1 * last.2 + at * length) / (last.2 + length);
                last.2 += length;
            }
            _ => edges.push((way, at, length, i)),
        }
    }
    let mut out: Vec<DVec2> = Vec::new();
    for k in 0..edges.len() {
        let (before, after) = (edges[(k + edges.len() - 1) % edges.len()], edges[k]);
        let mut p = ring[after.3];
        match (before.0, after.0) {
            (Some(a), Some(b)) if a == b => {
                let mut q = p;
                q[a] = before.1;
                out.push(q);
                p[a] = after.1;
            }
            (a, b) => {
                if let Some(a) = a { p[a] = before.1; }
                if let Some(b) = b { p[b] = after.1; }
            }
        }
        out.push(p);
    }
    out.dedup_by(|a, b| a.distance(*b) < 0.05);
    let kept: Vec<_> = (0..out.len()).filter(|&i| {
        let (a, b, c) = (out[(i + out.len() - 1) % out.len()], out[i], out[(i + 1) % out.len()]);
        (b - a).perp_dot(c - b).abs() > 1e-6
    }).map(|i| out[i]).collect();
    let size = |r: &[DVec2]| area(&r.iter().map(|p| p.to_array()).collect::<Vec<_>>());
    if kept.len() >= 4 && (size(&kept) / size(ring) - 1.).abs() < 0.15 { kept } else { ring.to_vec() }
}

/// The roofs of the returns `points` (frame coordinates and height), of
/// which all belong to the building, that stands on `ground`.
pub fn measure(points: &[DVec3], ground: f64, scale: &Scale) -> Vec<Terrace> {
    let cell = scale.cell;
    let (mut lo, mut hi) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
    for p in points {
        lo = lo.min(p.truncate());
        hi = hi.max(p.truncate());
    }
    if points.is_empty() { return Vec::new(); }
    lo -= 2. * cell;
    let size = ((hi - lo) / cell).ceil() + 2.;
    let cells = Cells { lo, cell, columns: size.x as usize, rows: size.y as usize };
    let count = cells.columns * cells.rows;
    let mut sorted = vec![Vec::new(); count];
    for p in points {
        let q = (p.truncate() - lo) / cell;
        sorted[q.y as usize * cells.columns + q.x as usize].push(p.z);
    }
    let raw: Vec<Option<f64>> = sorted.iter_mut().map(|v| (!v.is_empty()).then(|| median(v))).collect();
    // A pipe or a vent is one cell in nine.
    let mut heights: Vec<Option<f64>> = (0..count).map(|n| {
        raw[n]?;
        let (c, r) = ((n % cells.columns) as i64, (n / cells.columns) as i64);
        let mut near: Vec<f64> = (-1..=1).flat_map(|dr| (-1..=1).map(move |dc| (c + dc, r + dr)))
            .filter(|&(c, r)| c >= 0 && r >= 0 && c < cells.columns as i64 && r < cells.rows as i64)
            .filter_map(|(c, r)| raw[r as usize * cells.columns + c as usize]).collect();
        (near.len() >= 3).then(|| median(&mut near))
    }).collect();
    // Cells no pulse came back from, between cells of a roof.
    for _ in 0..(3. / cell) as usize {
        let old = heights.clone();
        for n in 0..count {
            if old[n].is_none() {
                let mut near: Vec<f64> = cells.beside(n).filter_map(|m| old[m]).collect();
                if near.len() >= 3 { heights[n] = Some(median(&mut near)); }
            }
        }
    }
    let mut region = vec![NONE; count];
    let mut members: Vec<Vec<usize>> = Vec::new();
    for start in 0..count {
        if heights[start].is_none() || region[start] != NONE { continue; }
        let id = members.len();
        region[start] = id;
        let mut group = vec![start];
        let mut next = 0;
        while next < group.len() {
            let n = group[next];
            next += 1;
            for m in cells.beside(n) {
                if region[m] == NONE && heights[m].is_some_and(|h| (h - heights[n].unwrap()).abs() < scale.step) {
                    region[m] = id;
                    group.push(m);
                }
            }
        }
        members.push(group);
    }
    let least = (scale.least / (cell * cell)).ceil() as usize;
    let core = (scale.core / (cell * cell)).ceil() as usize;
    let inner = |n: usize| {
        let (c, r) = (n % cells.columns, n / cells.columns);
        c > 0 && r > 0 && c + 1 < cells.columns && r + 1 < cells.rows
            && (r - 1..=r + 1).all(|r| (c - 1..=c + 1).all(|c| region[r * cells.columns + c] == region[n]))
    };
    let small: Vec<bool> = members.iter().map(|m| m.len() < least || m.iter().filter(|&&n| inner(n)).count() < core).collect();
    if small.iter().all(|s| *s) { return Vec::new(); }
    let mut open: Vec<usize> = (0..count).filter(|&n| region[n] != NONE && small[region[n]]).collect();
    for &n in &open { region[n] = NONE; }
    while !open.is_empty() {
        let found: Vec<(usize, usize)> = open.iter().filter_map(|&n| {
            let mut near = BTreeMap::<usize, usize>::new();
            for m in cells.beside(n) { if region[m] != NONE { *near.entry(region[m]).or_default() += 1; } }
            near.into_iter().max_by_key(|&(_, k)| k).map(|(id, _)| (n, id))
        }).collect();
        if found.is_empty() { break; }
        for (n, id) in found { region[n] = id; }
        open.retain(|&n| region[n] == NONE);
    }
    struct Roof { id: usize, middle: f64, terrace: Terrace }
    let mut roofs: Vec<Roof> = Vec::new();
    for (id, group) in members.iter().enumerate().filter(|(id, _)| !small[*id]) {
        let mut z: Vec<f64> = group.iter().map(|&n| heights[n].unwrap()).collect();
        let middle = median(&mut z);
        let spread = |fit: &dyn Fn(DVec2) -> f64| group.iter().map(|&n| (heights[n].unwrap() - fit(cells.middle(n))).powi(2)).sum::<f64>();
        let flat = spread(&|_| middle);
        let mut best = (0.35 * flat, None, middle, middle);
        for axis in 0..2 {
            let (a, b) = group.iter().map(|&n| cells.middle(n)[axis]).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
            let (ridge, half) = ((a + b) / 2., (b - a) / 2.);
            let samples = || group.iter().map(|&n| ((cells.middle(n)[axis] - ridge).abs(), heights[n].unwrap()));
            let k = group.len() as f64;
            let (sx, sy) = samples().fold((0., 0.), |(x, y), (p, q)| (x + p / k, y + q / k));
            let (sxy, sxx) = samples().fold((0., 0.), |(x, y), (p, q)| (x + (p - sx) * (q - sy), y + (p - sx) * (p - sx)));
            let slope = sxy / sxx.max(1e-9);
            let top = sy - slope * sx;
            let left = spread(&|q| top + slope * (q[axis] - ridge).abs());
            if slope * half < -0.3 && left < best.0 {
                best = (left, Some((axis, ridge, slope)), top, top + slope * half);
            }
        }
        roofs.push(Roof { id, middle, terrace: Terrace { rings: Vec::new(), bottom: ground, low: best.3, top: best.2, gable: best.1, area: group.len() as f64 * cell * cell } });
    }
    roofs.sort_by(|a, b| a.middle.total_cmp(&b.middle).then(a.id.cmp(&b.id)));
    let rank: BTreeMap<usize, usize> = roofs.iter().enumerate().map(|(k, r)| (r.id, k)).collect();
    let ranks: Vec<usize> = region.iter().map(|id| rank.get(id).copied().unwrap_or(NONE)).collect();
    // The cells of a roof and of every higher one it reaches: what its
    // walls go round.
    let mut under: Vec<Vec<bool>> = Vec::new();
    // A roof with no outline, or no step up to it, is left out: nothing
    // stands on it.
    let mut kept: Vec<bool> = Vec::new();
    for k in 0..roofs.len() {
        let mut mask = vec![false; count];
        let mut queue: Vec<usize> = (0..count).filter(|&n| ranks[n] == k).collect();
        for &n in &queue { mask[n] = true; }
        while let Some(n) = queue.pop() {
            for m in cells.beside(n) {
                if !mask[m] && ranks[m] != NONE && ranks[m] >= k { mask[m] = true; queue.push(m); }
            }
        }
        let own: Vec<usize> = (0..count).filter(|&n| ranks[n] == k).collect();
        if let Some(parent) = (0..k).rev().find(|&j| kept[j] && own.iter().filter(|&&n| under[j][n]).count() * 2 > own.len()) {
            roofs[k].terrace.bottom = roofs[parent].terrace.low.min(roofs[k].terrace.low) - 0.05;
        }
        // Each cell as most of its neighbourhood is, twice.
        for _ in 0..2 {
            let old = mask.clone();
            for r in 1..cells.rows - 1 {
                for c in 1..cells.columns - 1 {
                    let near = (r - 1..=r + 1).flat_map(|r| (c - 1..=c + 1).map(move |c| (c, r))).filter(|&(c, r)| old[r * cells.columns + c]).count();
                    mask[r * cells.columns + c] = near >= 5;
                }
            }
        }
        let rings = borders(cells.columns, cells.rows, |c, r| c >= 0 && r >= 0 && c < cells.columns as i64 && r < cells.rows as i64 && mask[r as usize * cells.columns + c as usize]);
        let mut rings: Vec<Vec<DVec2>> = rings.into_iter().map(|ring| {
            let corner = |(c, r): (i64, i64)| lo + DVec2::new(c as f64, r as f64) * cell;
            let points: Vec<DVec2> = (0..ring.len()).map(|n| (corner(ring[n]) + corner(ring[(n + 1) % ring.len()])) / 2.).collect();
            squared(&simplified(&points, scale.tolerance), scale.tolerance)
        }).filter(|r| r.len() >= 3).collect();
        let size = |r: &Vec<DVec2>| area(&r.iter().map(|p| p.to_array()).collect::<Vec<_>>());
        rings.retain(|r| size(r).abs() >= scale.least);
        rings.sort_by(|a, b| size(b).total_cmp(&size(a)));
        // The mask is one piece: one outline, and holes.
        let mut outer = true;
        rings.retain(|r| size(r) < 0. || std::mem::take(&mut outer));
        let t = &mut roofs[k].terrace;
        t.rings = rings;
        kept.push(t.rings.first().is_some_and(|r| r.len() >= 3) && t.top > t.bottom + 0.3);
        under.push(mask);
    }
    roofs.into_iter().zip(kept).filter_map(|(r, kept)| kept.then_some(r.terrace)).collect()
}
