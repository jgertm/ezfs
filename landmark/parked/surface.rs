//! The outside of a part as a grid of places, measured on its triangles with
//! lines from the outside: one closed skin, whatever pieces are under it.

use std::collections::HashMap;

use glam::{Vec2, Vec3};
use landmark_format::mesh::{FaceVertex, Faces, Section};

use crate::{
    simplify::{Mesh, simplified},
    sky,
    soup::Face,
};

/// Triangles with their finish.
pub type Painted = (Face, u8);

/// Where a plane cuts a triangle, in the plane.
fn cut(face: &Face, axis: usize, at: f32) -> Option<[Vec3; 2]> {
    let off = face.at.map(|p| p[axis] - at);
    if off.iter().all(|&d| d > 0.0) || off.iter().all(|&d| d <= 0.0) {
        return None;
    }
    let mut ends = (0..3).filter(|&k| (off[k] > 0.0) != (off[(k + 1) % 3] > 0.0)).map(|k| {
        let (a, b) = (face.at[k], face.at[(k + 1) % 3]);
        a + (b - a) * (off[k] / (off[k] - off[(k + 1) % 3]))
    });
    Some([ends.next()?, ends.next()?])
}

/// A part's section at a station: the pieces of its outline.
pub struct Slice {
    pieces: Vec<([Vec2; 2], u8)>,
}

impl Slice {
    /// `across` are the two axes of the plane, in the slice's order.
    pub fn of<'a>(faces: impl Iterator<Item = &'a Painted>, axis: usize, at: f32, across: [usize; 2]) -> Slice {
        let flat = |p: Vec3| Vec2::new(p[across[0]], p[across[1]]);
        Slice { pieces: faces.filter_map(|(face, finish)| Some((cut(face, axis, at)?.map(flat), *finish))).collect() }
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    pub fn bounds(&self) -> [Vec2; 2] {
        self.pieces.iter().flat_map(|(ends, _)| ends).fold([Vec2::INFINITY, Vec2::NEG_INFINITY], |[low, high], &p| [low.min(p), high.max(p)])
    }

    /// Every place where a line crosses the outline: how far along `way` from
    /// `from`, and the finish there.
    fn crossings(&self, from: Vec2, way: Vec2) -> impl Iterator<Item = (f32, u8)> + '_ {
        self.pieces.iter().filter_map(move |([a, b], finish)| {
            let (p, q) = (way.perp_dot(*a - from), way.perp_dot(*b - from));
            ((p > 0.0) != (q > 0.0)).then(|| ((*a + (*b - *a) * (p / (p - q)) - from).dot(way), *finish))
        })
    }

    /// The outermost crossing.
    pub fn outermost(&self, from: Vec2, way: Vec2) -> Option<(f32, u8)> {
        self.crossings(from, way).filter(|c| c.0 > 0.0).max_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// The highest and the lowest crossing of an upright line.
    pub fn column(&self, x: f32) -> Option<[(f32, u8); 2]> {
        let all: Vec<_> = self.crossings(Vec2::new(x, 0.0), Vec2::Y).collect();
        let high = all.iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
        Some([*high, *all.iter().min_by(|a, b| a.0.total_cmp(&b.0))?])
    }
}

/// A row of windows on both sides of a body.
#[derive(Clone, Copy, Debug)]
pub struct Windows {
    /// The first one's middle and the last one's, forward and up, and how far
    /// apart they are.
    pub first: Vec2,
    pub last: Vec2,
    pub pitch: f32,
    /// How high the belt is that the finish's panes are on: a pane is `PANE`
    /// of it high.
    pub belt: f32,
    pub finish: u8,
}

impl Windows {
    fn ends(&self) -> [f32; 2] {
        [self.last.x - self.pitch / 2.0, self.first.x + self.pitch / 2.0]
    }

    /// The height of the row's middle at a station.
    pub fn height(&self, x: f32) -> f32 {
        self.first.y + (x - self.first.x) * (self.last.y - self.first.y) / (self.last.x - self.first.x)
    }

    fn texture(&self, p: Vec3) -> [f32; 2] {
        [(self.first.x - p.x) / self.pitch + 0.5, (p.z - self.height(p.x)) / self.belt + 0.5]
    }
}

/// A body along x: a grid of places round it from the tail to the nose.
pub struct Body {
    rows: Vec<Vec<Vec3>>,
    centres: Vec<Vec3>,
    /// The finish at each place of the grid.
    finishes: Vec<Vec<u8>>,
    /// How many of its last rows close the front.
    ahead: usize,
    intake: Option<Intake>,
    windows: Option<Windows>,
    /// Its triangles, cut where the paint changes.
    cells: Vec<([Vec3; 3], u8)>,
}

/// The stations of a body and the places round it.
const STATIONS: usize = 200;
const ROUND: usize = 120;
/// How often the place between two finishes is halved to find their edge.
const HALVES: usize = 6;

/// A body as lines from inside it find it: each at a station and an angle.
struct Round<'a> {
    faces: &'a [Painted],
    middle: Option<Vec2>,
    ends: [f32; 2],
}

impl Round<'_> {
    fn slice(&self, x: f32) -> (Slice, Vec2) {
        // Not at a corner of the skin, where the cut is a point.
        let x = x.clamp(self.ends[0], self.ends[1]) + 1.3e-5;
        let s = Slice::of(self.faces.iter(), 0, x, [1, 2]);
        let [a, b] = s.bounds();
        let centre = self.middle.unwrap_or(Vec2::new(0.0, (a.y + b.y) / 2.0));
        (s, centre)
    }

    fn at(&self, x: f32, (slice, from): &(Slice, Vec2), angle: f32) -> Option<(Vec3, u8)> {
        let way = Vec2::from_angle(angle);
        slice.outermost(*from, way).map(|(t, finish)| {
            let p = *from + way * t;
            (Vec3::new(x, p.x, p.y), finish)
        })
    }
}

/// A corner of a cell: its station and its angle, where that is, and its
/// finish.
type Corner = ([f32; 2], Vec3, u8);

impl Body {
    /// `middle` is the line that the places go round; without it, the middle
    /// of each section, on x. Paint that is not as wide as `narrow` is left
    /// out.
    pub fn of(faces: &[Painted], middle: Option<Vec2>, windows: Option<Windows>, intake: Option<Intake>, narrow: f32) -> Body {
        let [low, high] = crate::soup::bounds(faces.iter().flat_map(|(f, _)| f.at));
        let length = high.x - low.x;
        let round = Round { faces, middle, ends: [low.x + 1e-4 * length, high.x - 1e-4 * length] };
        // Closer together at the ends, which are round.
        let mut stations: Vec<f32> = (0..STATIONS).map(|n| {
            let t = n as f32 / (STATIONS - 1) as f32;
            low.x + length * (0.7 * t + 0.3 * (1.0 - (std::f32::consts::PI * t).cos()) / 2.0)
        }).collect();
        stations.extend(windows.iter().flat_map(Windows::ends));
        stations.sort_by(f32::total_cmp);
        // The angles at which a body meets the edges of the windows' belt.
        let belt = |x: f32| windows.map(|w| {
            let [back, front] = w.ends();
            let x = x.clamp(back, front);
            let s = round.slice(x);
            [-0.5, 0.5].map(|edge| {
                let z = w.height(x) + edge * w.belt;
                let (mut under, mut over) = (-1.3f32, 1.3f32);
                for _ in 0..24 {
                    let angle = (under + over) / 2.0;
                    if round.at(x, &s, angle).is_none_or(|(p, _)| p.z < z) { under = angle } else { over = angle }
                }
                (under + over) / 2.0
            })
        });
        let angles = |x: f32| -> Vec<f32> {
            let pi = std::f32::consts::PI;
            let run = |from: f32, to: f32, count: usize| (0..count).map(move |n| from + (to - from) * n as f32 / count as f32);
            let Some([low, high]) = belt(x) else { return run(0.0, 2.0 * pi, ROUND).collect() };
            let over = ROUND / 2 - 1;
            run(low, high, 1).chain(run(high, pi - high, over)).chain(run(pi - high, pi - low, 1)).chain(run(pi - low, 2.0 * pi + low, over)).collect()
        };
        let made: Vec<Vec<Corner>> = laps::parallel::map_range(stations.len(), |n| {
            let x = stations[n];
            let s = round.slice(x);
            let mut row: Vec<Option<Corner>> = angles(x).into_iter().map(|a| round.at(x, &s, a).map(|(p, finish)| ([x, a], p, finish))).collect();
            // An engine stands a little askew: its ends are where all of it is.
            if intake.is_some() && row.iter().flatten().count() * 10 < 9 * row.len() {
                return vec![];
            }
            // A line that meets no skin, at a gap, goes by the last one.
            let any = row.iter().flatten().next().copied();
            for k in 0..row.len() {
                row[k] = row[k].or(if k > 0 { row[k - 1] } else { any });
            }
            row.into_iter().flatten().collect()
        });
        let mut made: Vec<Vec<Corner>> = made.into_iter().filter(|row| !row.is_empty()).collect();
        widened(&mut made, narrow);
        smoothed(&mut made, narrow);
        let count = made[0].len();
        let belted = |r: usize, k: usize| windows.filter(|w| {
            let [back, front] = w.ends();
            (k == 0 || k == ROUND / 2) && (back..front).contains(&((made[r][0].0[0] + made[r + 1][0].0[0]) / 2.0))
        });
        let split = laps::parallel::map_range(made.len() - 1, |r| (0..count).flat_map(|k| {
            let next = |row: &[Corner]| if k + 1 < count { row[k + 1] } else { let (p, at, f) = row[0]; ([p[0], p[1] + std::f32::consts::TAU], at, f) };
            let [a, b, c, d] = [made[r][k], next(&made[r]), next(&made[r + 1]), made[r + 1][k]];
            [[a, b, c], [a, c, d]].into_iter().flat_map(|t| match belted(r, k) {
                Some(w) => vec![(t.map(|c| c.1), w.finish)],
                None => parted(&round, t),
            }).collect::<Vec<_>>()
        }).collect::<Vec<_>>());
        let mut cells: Vec<([Vec3; 3], u8)> = split.into_iter().flatten().collect();
        let mut rows: Vec<Vec<Vec3>> = made.iter().map(|row| row.iter().map(|c| c.1).collect()).collect();
        // The place that its lines start from: from there an end is seen whole,
        // so that no triangle of the end lies over another.
        let centre = |row: &[Vec3]| { let (_, from) = round.slice(row[0].x); Vec3::new(row[0].x, from.x, from.y) };
        // It is closed at each end; an engine's front by its dark throat.
        let mut shut = |from: &[Vec3], to: &[Vec3], finish: u8| {
            for k in 0..count {
                let next = (k + 1) % count;
                cells.extend([([from[k], from[next], to[next]], finish), ([from[k], to[next], to[k]], finish)]);
            }
        };
        let (tail, nose) = (rows[0].clone(), rows[rows.len() - 1].clone());
        let (back, front) = (vec![centre(&tail); count], centre(&nose));
        shut(&back, &tail, made[0][0].2);
        let last = made[made.len() - 1][0].2;
        let mut ahead = Vec::new();
        match intake {
            Some(Intake::Deep) => {
                let throat: Vec<Vec3> = nose.iter().map(|p| front + (*p - front) * 0.86).collect();
                let fan = vec![front - Vec3::X * 0.5 * nose[0].distance(front); count];
                shut(&nose, &throat, crate::finish::METAL);
                shut(&throat, &fan, crate::finish::DARK);
                ahead.extend([throat, fan]);
            }
            flat => {
                let point = vec![front; count];
                shut(&nose, &point, if flat.is_some() { crate::finish::DARK } else { last });
                ahead.push(point);
            }
        }
        rows.insert(0, back);
        let mut finishes: Vec<Vec<u8>> = made.iter().map(|row| row.iter().map(|c| c.2).collect()).collect();
        finishes.insert(0, finishes[0].clone());
        let closed = ahead.len();
        rows.extend(ahead);
        let centres = rows.iter().map(|row| {
            let [low, high] = crate::soup::bounds(row.iter().copied());
            (low + high) / 2.0
        }).collect();
        Body { rows, centres, finishes, ahead: closed, intake, windows, cells }
    }

    /// The right and the left side at each station.
    pub fn plan(&self) -> impl Iterator<Item = (f32, [f32; 2])> + '_ {
        self.rows.iter().map(|row| (row[0].x, row.iter().fold([f32::INFINITY, f32::NEG_INFINITY], |[a, b], p| [a.min(p.y), b.max(p.y)])))
    }

    /// Its triangles at a tolerance, m, the lines of its paint counting for
    /// `lines` of it (`simplified`).
    pub fn faces(&self, tolerance: f64, lines: f64) -> Faces {
        self.finished(&simplified(&Mesh::of(self.cells.iter().copied()), tolerance, lines))
    }

    /// The same as a few rings of `sides` places each: for what is round, or
    /// only a few pixels wide.
    pub fn rings(&self, tolerance: f32, sides: usize) -> Faces {
        let last = self.rows.len() - 1 - self.ahead;
        let edges: Vec<[Vec3; 2]> = self.rows.iter().map(|row| crate::soup::bounds(row.iter().copied())).collect();
        let count = self.rows[0].len();
        // The finish of most of a row, where the paint goes round the body.
        let most = |from: [usize; 2], to: [usize; 2]| {
            let mut found = [0usize; 256];
            (from[0]..to[0]).for_each(|r| (from[1]..to[1]).for_each(|k| found[usize::from(self.finishes[r][k % count])] += 1));
            (0..=255u8).max_by_key(|f| found[usize::from(*f)]).expect("a finish")
        };
        let mut held = vec![1, last];
        let whole: Vec<u8> = (0..=last).map(|r| most([r, 0], [r + 1, count])).collect();
        let mut from = 1;
        for r in 2..=last {
            if whole[r] != whole[from] {
                if from > 1 && self.rows[r][0].x - self.rows[from][0].x > tolerance {
                    held.push(from);
                }
                from = r;
            }
        }
        // Where glass begins or ends on a side that is wide enough to show it.
        let corner = |k: usize| (2 * k + 1) * count / (2 * sides);
        if sides >= 8 {
            for k in 0..sides {
                let shown: Vec<bool> = (0..=last).map(|r| most([r, corner(k)], [r + 1, corner(k + 1)]) == crate::finish::GLASS).collect();
                let ends: Vec<usize> = (2..=last).filter(|&r| shown[r] != shown[r - 1]).collect();
                held.extend(ends.chunks_exact(2).filter(|p| self.rows[p[1]][0].x - self.rows[p[0]][0].x > tolerance).flatten());
            }
        }
        held.sort_unstable();
        held.dedup();
        loop {
            let worst = held.windows(2).flat_map(|pair| {
                let (a, b) = (edges[pair[0]], edges[pair[1]]);
                let edges = &edges;
                (pair[0] + 1..pair[1]).map(move |r| {
                    let t = (edges[r][0].x - a[0].x) / (b[0].x - a[0].x).max(1e-6);
                    ((0..2).map(|k| (a[k].lerp(b[k], t) - edges[r][k]).abs().max_element()).fold(0.0, f32::max), r)
                })
            }).max_by(|a, b| a.0.total_cmp(&b.0));
            match worst {
                Some((off, r)) if off > tolerance => {
                    held.push(r);
                    held.sort_unstable();
                }
                _ => break,
            }
        }
        held.insert(0, 0);
        held.extend(last + 1..self.rows.len());
        // As wide in the mean as what is round.
        let half = std::f32::consts::PI / sides as f32;
        let wide = half / half.sin();
        let place = |r: usize, k: usize| {
            let centre = self.centres[r];
            centre + (self.rows[r][corner(k) % count] - centre) * wide
        };
        let cells = held.windows(2).flat_map(|pair| (0..sides).flat_map(|k| {
            let (r, q) = (pair[0], pair[1]);
            let [a, b, c, d] = [place(r, k), place(r, (k + 1) % sides), place(q, (k + 1) % sides), place(q, k)];
            let finish = if r >= last { self.throat(r - last) } else { most([r, corner(k)], [q, corner(k + 1)]) };
            [([a, b, c], finish), ([a, c, d], finish)]
        }).collect::<Vec<_>>());
        self.finished(&Mesh::of(cells))
    }

    /// The finish of a row of cells that closes the front.
    fn throat(&self, n: usize) -> u8 {
        match (self.intake, n) {
            (None, _) => self.finishes[self.finishes.len() - 1][0],
            (Some(Intake::Deep), 0) => crate::finish::METAL,
            _ => crate::finish::DARK,
        }
    }

    fn finished(&self, mesh: &Mesh) -> Faces {
        let grid: Vec<(Vec3, usize)> = self.rows.iter().enumerate().flat_map(|(r, row)| row.iter().map(move |p| (*p, r))).collect();
        let nearest = laps::parallel::map_range(mesh.places.len(), |n| {
            let at = mesh.places[n];
            grid.iter().min_by(|a, b| a.0.distance_squared(at).total_cmp(&b.0.distance_squared(at))).expect("a grid").1
        });
        let reach = (self.rows[self.rows.len() - 1][0].x - self.rows[0][0].x) / 2.0;
        let normals = mesh.normals(ROUNDED);
        let size = |row: &[Vec3], centre: Vec3| row.iter().fold(Vec3::splat(1e-3), |half, p| half.max((*p - centre).abs()));
        // A tip is as thick as half of the body at least: its triangles reach far
        // from it, and are not to fade towards it.
        let least = self.rows.iter().zip(&self.centres).map(|(row, centre)| size(row, *centre)).fold(Vec3::ZERO, Vec3::max) / 2.0;
        let mut out = Builder::default();
        for (&(t, finish), normals) in mesh.triangles.iter().zip(&normals) {
            let corners = [0, 1, 2].map(|c| {
                let r = nearest[t[c] as usize];
                let (at, normal) = (mesh.places[t[c] as usize], normals[c]);
                let (centre, row) = (self.centres[r], &self.rows[r]);
                let half = size(row, centre).max(least);
                let section = out.section(Section { right: Vec3::Y * half.y, up: Vec3::Z * half.z, reach });
                let off = at - centre;
                let texture = self.windows.filter(|w| w.finish == finish).map_or([0.0; 2], |w| w.texture(at));
                out.vertex(FaceVertex { position: at, uv: [off.y / half.y, off.z / half.z].map(|v| v.clamp(-1.0, 1.0)), section, normal, material: finish, light: sky(normal.z), texture })
            });
            out.triangle(corners);
        }
        out.faces
    }
}

/// The cosine of the sharpest angle that a body is shaded round, whose rings
/// have few sides: 70 degrees.
const ROUNDED: f32 = 0.34;

/// Paints over what is narrower than `narrow`: along the body, a gap in a
/// stripe or a window; round it, a line.
fn widened(rows: &mut [Vec<Corner>], narrow: f32) {
    let count = rows[0].len();
    for k in 0..count {
        let mut from = 0;
        for r in 1..rows.len() {
            if rows[r][k].2 != rows[from][k].2 {
                let finish = rows[r][k].2;
                let long = rows[r][k].1.x - rows[from][k].1.x;
                // The paint before it and behind it is longer than it is.
                let more = || {
                    let before = (0..from).rev().take_while(|&n| rows[n][k].2 == finish).last().unwrap_or(from);
                    let after = (r..rows.len()).take_while(|&n| rows[n][k].2 == finish).last().unwrap_or(r);
                    rows[from][k].1.x - rows[before][k].1.x > long && rows[after][k].1.x - rows[r][k].1.x > long
                };
                if from > 0 && finish == rows[from - 1][k].2 && long < GAP * narrow && more() {
                    rows[from..r].iter_mut().for_each(|row| row[k].2 = finish);
                }
                from = (0..r).rev().take_while(|&n| rows[n][k].2 == rows[r][k].2).last().unwrap_or(r);
            }
        }
    }
    for row in rows.iter_mut() {
        // From a place where the paint changes, round once.
        let Some(start) = (0..count).find(|&k| row[k].2 != row[(k + count - 1) % count].2) else { continue };
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for n in 0..count {
            let k = (start + n) % count;
            if n > 0 && row[k].2 == row[(k + count - 1) % count].2 {
                runs.last_mut().expect("a run").1 += 1;
            } else {
                runs.push((k, 1));
            }
        }
        let width = |row: &[Corner], (k, n): (usize, usize)| (0..n).map(|m| row[(k + m) % count].1.distance(row[(k + m + 1) % count].1)).sum::<f32>();
        let wide: Vec<f32> = runs.iter().map(|&run| width(row, run)).collect();
        let old: Vec<u8> = runs.iter().map(|run| row[run.0].2).collect();
        for (n, &(k, long)) in runs.iter().enumerate() {
            let (before, after) = ((n + runs.len() - 1) % runs.len(), (n + 1) % runs.len());
            if wide[n] < narrow {
                let finish = old[if wide[before] > wide[after] { before } else { after }];
                (0..long).for_each(|m| row[(k + m) % count].2 = finish);
            }
        }
    }
    // An end that is too small for paint has that of the body beside it.
    let small = |row: &[Corner]| (0..count).map(|k| row[k].1.distance(row[(k + 1) % count].1)).sum::<f32>() < 4.0 * narrow;
    let middle = rows.len() / 2;
    for r in middle + 1..rows.len() {
        if small(&rows[r]) {
            (0..count).for_each(|k| rows[r][k].2 = rows[r - 1][k].2);
        }
    }
    for r in (0..middle).rev() {
        if small(&rows[r]) {
            (0..count).for_each(|k| rows[r][k].2 = rows[r + 1][k].2);
        }
    }
}

/// Gives each place the finish of most of what is within `narrow` of it: an
/// edge of the paint is then as smooth as the level shows, and takes few
/// triangles.
fn smoothed(rows: &mut [Vec<Corner>], narrow: f32) {
    let count = rows[0].len();
    let old: Vec<Vec<(Vec3, u8)>> = rows.iter().map(|row| row.iter().map(|c| (c.1, c.2)).collect()).collect();
    // What a place stands for of the surface.
    let long = |r: usize| (old[(r + 1).min(old.len() - 1)][0].0.x - old[r.saturating_sub(1)][0].0.x).abs() / 2.0;
    let made = laps::parallel::map_range(rows.len(), |r| (0..count).map(|k| {
        let at = old[r][k].0;
        let mut found = [0.0f32; 256];
        let near = |q: usize| (old[q][0].0.x - at.x).abs() <= narrow;
        for q in (0..r).rev().take_while(|&q| near(q)).chain((r..old.len()).take_while(|&q| near(q))) {
            for way in [1, count - 1] {
                for m in usize::from(way > 1)..count / 2 {
                    let j = (k + m * way) % count;
                    let (p, finish) = old[q][j];
                    if p.distance(at) > narrow { break }
                    found[usize::from(finish)] += long(q) * p.distance(old[q][(j + 1) % count].0);
                }
            }
        }
        // Its own where two have as much.
        let own = old[r][k].1;
        (0..=255u8).filter(|&f| found[usize::from(f)] > 1.001 * found[usize::from(own)]).max_by(|&a, &b| found[usize::from(a)].total_cmp(&found[usize::from(b)])).unwrap_or(own)
    }).collect::<Vec<u8>>());
    for (row, made) in rows.iter_mut().zip(made) {
        row.iter_mut().zip(made).for_each(|(c, finish)| c.2 = finish);
    }
}

/// How many times as long as `narrow` a gap is that the paint goes over: it
/// is less of an outline than a stripe's edge. A choice.
const GAP: f32 = 4.0;

/// How the front of an engine is closed: with a lip and a throat, or flat.
#[derive(Clone, Copy, Debug)]
pub enum Intake {
    Deep,
    Flat,
}

/// A triangle of a body cut where its corners' finishes meet.
fn parted(round: &Round, t: [Corner; 3]) -> Vec<([Vec3; 3], u8)> {
    // The last place along a side that has the finish of `a`. Both triangles
    // at a side start from the same end of it, for one place.
    let edge = |a: &Corner, b: &Corner| {
        let (mut from, mut to) = if (a.0[0], a.0[1]) < (b.0[0], b.0[1]) { (*a, *b) } else { (*b, *a) };
        let own = from.2;
        // Where the paint is not the model's own any more, half way.
        let real = |c: &Corner| round.at(c.0[0], &round.slice(c.0[0]), c.0[1]).is_some_and(|(_, finish)| finish == c.2);
        if !real(&from) || !real(&to) {
            let [x, angle] = [0, 1].map(|k| (from.0[k] + to.0[k]) / 2.0);
            return round.at(x, &round.slice(x), angle).map_or((from.1 + to.1) / 2.0, |(at, _)| at);
        }
        for _ in 0..HALVES {
            let [x, angle] = [0, 1].map(|k| (from.0[k] + to.0[k]) / 2.0);
            let Some((at, finish)) = round.at(x, &round.slice(x), angle) else { break };
            if finish == own { from = ([x, angle], at, finish) } else { to = ([x, angle], at, finish) }
        }
        from.1
    };
    let Some(alone) = (0..3).find(|&k| t[(k + 1) % 3].2 == t[(k + 2) % 3].2) else {
        let [a, b, c] = t;
        let [p, q, r] = [edge(&a, &b), edge(&b, &c), edge(&c, &a)];
        return vec![([a.1, p, r], a.2), ([b.1, q, p], b.2), ([c.1, r, q], c.2), ([p, q, r], a.2)];
    };
    let [a, b, c] = [t[alone], t[(alone + 1) % 3], t[(alone + 2) % 3]];
    if a.2 == b.2 {
        return vec![([a.1, b.1, c.1], a.2)];
    }
    let (p, q) = (edge(&a, &b), edge(&a, &c));
    vec![([a.1, p, q], a.2), ([p, b.1, c.1], b.2), ([p, c.1, q], b.2)]
}

/// Collects vertices, each once.
#[derive(Default)]
pub struct Builder {
    pub faces: Faces,
    held: HashMap<([u32; 13], u8), u32>,
    sections: HashMap<[u32; 7], u16>,
}

impl Builder {
    pub fn section(&mut self, s: Section) -> u16 {
        let key = [s.right.x, s.right.y, s.right.z, s.up.x, s.up.y, s.up.z, s.reach].map(f32::to_bits);
        *self.sections.entry(key).or_insert_with(|| {
            self.faces.sections.push(s);
            u16::try_from(self.faces.sections.len() - 1).expect("few sections")
        })
    }

    pub fn vertex(&mut self, v: FaceVertex) -> u32 {
        let [x, y, z] = v.position.to_array();
        let [a, b, c] = (v.normal * 200.0).round().to_array();
        let key = [x, y, z, a, b, c, v.uv[0], v.uv[1], f32::from(v.section), v.light, v.texture[0], v.texture[1], 0.0].map(|v| (v + 0.0).to_bits());
        *self.held.entry((key, v.material)).or_insert_with(|| {
            self.faces.vertices.push(v);
            self.faces.vertices.len() as u32 - 1
        })
    }

    pub fn triangle(&mut self, t: [u32; 3]) {
        if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
            self.faces.indices.extend(t);
        }
    }
}

/// The two together.
pub fn joined(all: impl IntoIterator<Item = Faces>) -> Faces {
    all.into_iter().fold(Faces::default(), |mut out, next| {
        let (first, sections) = (out.vertices.len() as u32, out.sections.len() as u16);
        out.sections.extend(next.sections);
        out.vertices.extend(next.vertices.into_iter().map(|v| FaceVertex { section: v.section + sections, ..v }));
        out.indices.extend(next.indices.into_iter().map(|n| n + first));
        out
    })
}
