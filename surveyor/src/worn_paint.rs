//! Paint found by how strongly it sends a laser pulse back: the cells of a
//! pavement brighter than what is around them, each group cut into straight
//! strokes.
use glam::DVec2;

/// How bright the ground is in square cells, NaN where nothing came back.
pub struct Raster {
    pub lo: DVec2,
    pub cell: f64,
    pub columns: usize,
    pub rows: usize,
    pub values: Vec<f64>,
}
impl Raster {
    pub fn new(lo: DVec2, hi: DVec2, cell: f64, samples: &[(DVec2, f64)]) -> Raster {
        let size = ((hi - lo) / cell).ceil().max(DVec2::ONE);
        let (columns, rows) = (size.x as usize, size.y as usize);
        let mut sums = vec![(0., 0.); columns * rows];
        for (p, v) in samples {
            let q = ((*p - lo) / cell).floor();
            if q.x >= 0. && q.y >= 0. && q.x < size.x && q.y < size.y {
                let s = &mut sums[q.y as usize * columns + q.x as usize];
                s.0 += v;
                s.1 += 1.;
            }
        }
        Raster { lo, cell, columns, rows, values: sums.into_iter().map(|(v, n)| if n > 0. { v / n } else { f64::NAN }).collect() }
    }
    pub fn middle(&self, n: usize) -> DVec2 {
        self.lo + DVec2::new((n % self.columns) as f64 + 0.5, (n / self.columns) as f64 + 0.5) * self.cell
    }
    pub fn index(&self, p: DVec2) -> Option<usize> {
        let q = ((p - self.lo) / self.cell).floor();
        (q.x >= 0. && q.y >= 0. && q.x < self.columns as f64 && q.y < self.rows as f64).then(|| q.y as usize * self.columns + q.x as usize)
    }
    /// The mean of the cells `of` keeps in the square `reach` metres each way.
    pub fn around(&self, reach: f64, of: impl Fn(usize) -> bool + Sync) -> Vec<f64> {
        let (w, h) = (self.columns, self.rows);
        let mut table = vec![(0f64, 0f64); (w + 1) * (h + 1)];
        for r in 0..h {
            let mut row = (0., 0.);
            for c in 0..w {
                let n = r * w + c;
                if !self.values[n].is_nan() && of(n) { row = (row.0 + self.values[n], row.1 + 1.); }
                let above = table[r * (w + 1) + c + 1];
                table[(r + 1) * (w + 1) + c + 1] = (above.0 + row.0, above.1 + row.1);
            }
        }
        let k = (reach / self.cell).round() as usize;
        (0..w * h).map(|n| {
            let (c, r) = (n % w, n / w);
            let (a, b, e, f) = (c.saturating_sub(k), r.saturating_sub(k), (c + k + 1).min(w), (r + k + 1).min(h));
            let at = |c: usize, r: usize| table[r * (w + 1) + c];
            let part = |g: fn((f64, f64)) -> f64| g(at(e, f)) - g(at(a, f)) - g(at(e, b)) + g(at(a, b));
            let count = part(|v| v.1);
            if count > 0.5 { part(|v| v.0) / count } else { f64::NAN }
        }).collect()
    }
}

/// A painted stroke: its middle, the way it goes, and half its length and width.
#[derive(Clone, Copy)]
pub struct Stroke {
    pub middle: DVec2,
    pub along: DVec2,
    pub half: DVec2,
}
impl Stroke {
    /// Anticlockwise.
    pub fn corners(&self) -> [DVec2; 4] {
        let (a, b) = (self.along * self.half.x, self.along.perp() * self.half.y);
        [self.middle - a - b, self.middle + a - b, self.middle + a + b, self.middle - a + b]
    }
}

/// The least a stroke covers, m², and the widest one is, m.
pub struct Limits {
    pub least: f64,
    pub widest: f64,
}

fn cut(cells: Vec<DVec2>, cell: f64, limits: &Limits, out: &mut Vec<Stroke>) {
    let n = cells.len() as f64;
    if n * cell * cell < limits.least { return; }
    let mean = cells.iter().sum::<DVec2>() / n;
    let (mut xx, mut xy, mut yy) = (0., 0., 0.);
    for p in &cells {
        let d = *p - mean;
        xx += d.x * d.x;
        xy += d.x * d.y;
        yy += d.y * d.y;
    }
    let along = DVec2::from_angle(0.5 * (2. * xy).atan2(xx - yy));
    let (mut lo, mut hi) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
    for p in &cells {
        let d = *p - mean;
        let q = DVec2::new(d.dot(along), along.perp_dot(d));
        lo = lo.min(q);
        hi = hi.max(q);
    }
    let size = hi - lo + cell;
    let fill = n * cell * cell / (size.x * size.y);
    if fill >= 0.55 || size.x < 6. * cell {
        // As wide as what it covers.
        let half = DVec2::new(size.x, (n * cell * cell / size.x).max(0.6 * cell)) / 2.;
        if size.y <= limits.widest && 4. * half.x * half.y >= limits.least {
            let centre = (lo + hi) / 2.;
            out.push(Stroke { middle: mean + along * centre.x + along.perp() * centre.y, along, half });
        }
        return;
    }
    let (a, b): (Vec<_>, Vec<_>) = cells.into_iter().partition(|p| (*p - mean).dot(along) < 0.);
    if a.is_empty() || b.is_empty() { return; }
    cut(a, cell, limits, out);
    cut(b, cell, limits, out);
}

/// The strokes of the cells `bright` says are paint.
pub fn strokes(raster: &Raster, bright: &[bool], limits: &Limits) -> Vec<Stroke> {
    let (w, h) = (raster.columns as i64, raster.rows as i64);
    let mut seen = vec![false; bright.len()];
    let mut out = Vec::new();
    for start in 0..bright.len() {
        if seen[start] || !bright[start] { continue; }
        seen[start] = true;
        let mut group = vec![start];
        let mut next = 0;
        while next < group.len() {
            let (c, r) = (group[next] as i64 % w, group[next] as i64 / w);
            next += 1;
            for (dc, dr) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                let (c, r) = (c + dc, r + dr);
                if c >= 0 && r >= 0 && c < w && r < h {
                    let m = (r * w + c) as usize;
                    if bright[m] && !seen[m] { seen[m] = true; group.push(m); }
                }
            }
        }
        cut(group.into_iter().map(|n| raster.middle(n)).collect(), raster.cell, limits, &mut out);
    }
    out
}
