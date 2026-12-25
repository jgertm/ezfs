//! An airport's pavement and the paint on it as meshes laid on the
//! ground the page draws: `<name>.<level>.pav`, made by `modeller
//! airport` from the airport's pavement (`crate::pavement`) and the
//! built terrain, and drawn by the page with the airport's landmark
//! (`render/shaders/pavement.wgsl`).
//!
//! # Lying on the ground
//!
//! The terrain is drawn as two triangles a cell of its finest tile,
//! split from the south-west corner to the north-east, or of a coarser
//! tile, or every second or fourth sample of one: always triangles whose
//! sides are on the lattice of the finest tile's rows, columns and
//! those diagonals (`render::terrain`). The wheels stand on the finest
//! (`terrain::Tile::height`).
//!
//! - **Level 0** is cut along that lattice: every triangle of it lies
//!   in one cell's triangle, and each corner is at the height of the
//!   finest ground there. So it is exactly the finest ground drawn, and
//!   exactly what the wheels stand on.
//! - **Coarser levels** are cut along coarser lattices of the same
//!   lines, every 2, 4, ... up to 32 cells. Each square of the lattice is
//!   as coarse as holds it: no more than half the level's tolerance off
//!   the finest ground and with its slope, or with all the squares of the
//!   32 cells about it within that height. Each corner is lifted so that
//!   no triangle is below the finest ground anywhere (`lift`), and a fine
//!   square's edge is bent up to its coarser neighbour's (`settled`): a
//!   coarse level floats on the ground by a fraction of a pixel where it
//!   is drawn, and never sinks into it.
//!
//! The page draws the pavement after the terrain and tests it against
//! the terrain's depth with a window of a pixel of height
//! (`pavement.wgsl`): the terrain drawn at a coarser level of detail is
//! within a pixel of the finest ground (`app/src/terrain_view.rs`), so
//! the pavement is drawn wherever the ground under it is, and writes no
//! depth, so that everything after it is tested against the terrain.
//!
//! # Edges and paint
//!
//! An edge is drawn as the share of the pixel inside it, as a box
//! filter says, which is what the terrain's shader did for roads and
//! pavement before (`render/shaders/roads.wgsl`). Each vertex carries
//! four signed distances, m, positive inside, to four lines: for a mark
//! of paint its four sides; for pavement the nearest side of an outline
//! and the side facing it across the pavement, and a second side for a
//! corner, with the side facing that. Distances to a line are linear,
//! so they are exact anywhere in a triangle. The fragment shader takes
//! the share inside each from how fast it changes across the pixel, and
//! covers `max(s0 + s2 - 1, 0) * max(s1 + s3 - 1, 0)` of it: exact
//! across an edge, across a strip narrower than the pixel, and across
//! and along a stripe.
//!
//! Paint lies on pavement only: a mark is clipped to the level's
//! triangles of pavement, so a taxiway's line drawn by the map where
//! the lidar has grass, or a chevron past the end of a pad, is not
//! drawn there. Where paint is cut so, its end is the pavement's edge,
//! with no blur of its own.
//!
//! A vertex on an outline or a mark's side is pushed outwards by the
//! vertex shader, along `push`, as far on the ground as moves it a pixel
//! across the side on the screen (a pixel's footprint along the push is
//! less, where perspective shears a side seen at a slant),
//! so that the blur of the edge is drawn; each distance moves by
//! `slopes` times as much. Interior vertices stay. A push is held to
//! `cap`, half the grass between this pavement and the next.
//!
//! # Levels of detail
//!
//! A level of tolerance `t` has the outlines straightened to `t / 2`;
//! from 6.4 m, parts narrower than `t` are left out (an opening of the
//! outline by `t / 2`), and a mark whose longer side is shorter than
//! `t`. What a level leaves out that the level before has is faded out
//! in the level before as a pixel's footprint grows from half that
//! tolerance to it (`fade`), a pure function of the view: by the time
//! the coarser level is drawn, it was gone.
//!
//! # The file
//!
//! `landmark::paving` (`//landmark/format`) has the file, which the page
//! reads without this.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use glam::{DVec2, DVec3};
use terrain::{Tile, TileId};

pub use landmark::paving::{BLOCK, BLOCKS, Chunk, FAR, MAGIC, Paving, SQUARE, Vertex, f16_bits, f16_value};

#[path = "paving_far.rs"]
pub mod far_field;

use landmark::airport::{borders, simplified};
use landmark::pavement::{Area, Mark, Pavement, kind, twice_area};
use landmark_ground::Ground;


/// How near a side must be for pavement that does not touch it to be
/// blurred by it, m: a pixel's footprint at a grazing angle.
const REACH: f64 = 256.0;

/// The tolerance from which parts narrower than it are left out of a
/// level: the outline is opened on a raster of a quarter of it.
const OPENED_FROM: f64 = 6.0;

/// How far the traced edge of a survey's pavement is known to be from
/// where it is, m: a lidar cell either way (`surveyor::airport::CELL`,
/// 0.5 m: the edge is put on a cell's side and each cell is called paved
/// or not whole), and the survey's horizontal error, 0.22 m at 95% for
/// the 2025 San Francisco Bay–Delta lidar the airports are surveyed from
/// (USGS, via NOAA Digital Coast; `unclassified_roof_accuracy` in
/// assets/airports). At KSFO the trace wanders about runs that are in
/// truth straight by 0.27 m (root mean square, median of the runs; 0.56 m
/// at most), within it. An outline is fitted within it (`fitted`).
const TRACED: f64 = 0.75;

/// A traced outline fitted within `bound` of it, m: cut into the
/// fewest runs that stay within the bound (Douglas–Peucker), each run one
/// straight side; and where two runs both at least `LONG_RUN` long meet,
/// their corner moved onto their own lines, fitted by least squares
/// through the run's points of the trace: where the lines cross at a
/// turn, between them where they do not, by no more than half the bound.
/// A side that is in truth straight comes out one side through the middle
/// of the trace's steps, not along their edges; an edge in truth
/// irregular, or a curve, keeps what of it is larger than the bound. A
/// corner moves little and only between long runs, so that what lies
/// apart stays apart (moved freely, onto the lines' crossings, rings ran
/// into one another at KSFO).
pub fn fitted(ring: &[DVec2], bound: f64) -> Vec<DVec2> {
    let kept = simplified(ring, bound);
    if kept.len() < 3 {
        return kept;
    }
    // Where each kept vertex is in the ring, in order round it.
    let mut at: Vec<usize> = Vec::with_capacity(kept.len());
    let mut from = 0;
    for k in &kept {
        let Some(n) = (from..ring.len()).chain(0..from).find(|&n| ring[n] == *k) else { return kept };
        at.push(n);
        from = n;
    }
    // Each run's line through its points, by least squares, and its length.
    let runs: Vec<(DVec2, DVec2, f64)> = (0..at.len())
        .map(|r| {
            let (a, b) = (at[r], at[(r + 1) % at.len()]);
            let points: Vec<DVec2> = if a <= b { ring[a..=b].to_vec() } else { ring[a..].iter().chain(&ring[..=b]).copied().collect() };
            let middle = points.iter().copied().sum::<DVec2>() / points.len() as f64;
            let (mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0);
            for p in &points {
                let d = *p - middle;
                xx += d.x * d.x;
                yy += d.y * d.y;
                xy += d.x * d.y;
            }
            let angle = 0.5 * (2.0 * xy).atan2(xx - yy);
            let mut direction = DVec2::new(angle.cos(), angle.sin());
            if direction.dot(ring[b] - ring[a]) < 0.0 {
                direction = -direction;
            }
            (middle, direction, ring[a].distance(ring[b]))
        })
        .collect();
    (0..at.len())
        .map(|r| {
            let (before, after) = (runs[(r + at.len() - 1) % at.len()], runs[r]);
            let traced = ring[at[r]];
            if before.2 < LONG_RUN || after.2 < LONG_RUN {
                return traced;
            }
            let onto = |(m, d, _): (DVec2, DVec2, f64)| m + d * (traced - m).dot(d);
            let cross = before.1.perp_dot(after.1);
            let moved = if cross.abs() > 0.1 {
                // Where the two lines cross.
                before.0 + before.1 * ((after.0 - before.0).perp_dot(after.1) / cross)
            } else {
                (onto(before) + onto(after)) / 2.0
            };
            if moved.distance(traced) <= bound / 2.0 { moved } else { traced }
        })
        .collect()
}

/// The least length of the two runs a fitted corner is moved between, m:
/// a run of a few cells is the trace's own noise, not an edge to fit.
const LONG_RUN: f64 = 10.0;

/// How far the normals of a square cut coarsely by itself may be from the
/// finest ground's, as the length of the difference of unit vectors: 2.3
/// degrees. The light on it is shaded by them, and seen at a slant the
/// slope sets the pixel's footprint its paint and lamps are drawn by.
const NORMAL_ERROR: f64 = 0.04;

/// The coarsest lattice a level is cut along, in cells of the finest.
const COARSEST_STRIDE: i64 = SQUARE as i64;

/// The lattice of the finest terrain's samples, counted in cells from
/// the antimeridian and the south pole: what the ground is drawn on.
struct Lattice<'a> {
    ground: &'a Ground,
    level: u8,
    /// A cell's side, degrees.
    cell: f64,
    /// The tile the lattice is counted from, so that its numbers are
    /// small and areas worked out from them exact enough.
    origin: (i64, i64),
}

impl Lattice<'_> {
    fn uv(&self, lat: f64, lon: f64) -> DVec2 {
        DVec2::new((lon + 180.0) / self.cell - 256.0 * self.origin.0 as f64, (lat + 90.0) / self.cell - 256.0 * self.origin.1 as f64)
    }

    fn degrees(&self, uv: DVec2) -> (f64, f64) {
        ((uv.y + 256.0 * self.origin.1 as f64) * self.cell - 90.0, (uv.x + 256.0 * self.origin.0 as f64) * self.cell - 180.0)
    }

    /// The tile `x, y` tiles east and north of the origin's.
    fn tile_id(&self, x: i64, y: i64) -> TileId {
        TileId { level: self.level, x: (x + self.origin.0) as u32, y: (y + self.origin.1) as u32 }
    }

    fn tile(&self, x: i64, y: i64) -> Option<Arc<Tile>> {
        self.ground.tile(self.tile_id(x, y))
    }

    /// The tile a cell of the lattice whose south-west corner is `c` is
    /// in, and where the lattice's origin is in that tile's units.
    /// The chunk a corner of the lattice is in: its tile, and which block
    /// of it (`BLOCK`).
    fn chunk_of(&self, c: (i64, i64)) -> (TileId, u32) {
        let (tile, offset) = self.tile_of(c);
        let (i, j) = ((c.0 as f64 + offset.x) as u32 / BLOCK, (c.1 as f64 + offset.y) as u32 / BLOCK);
        (tile, i + j * BLOCKS)
    }

    fn tile_of(&self, c: (i64, i64)) -> (TileId, DVec2) {
        let (x, y) = (c.0.div_euclid(256), c.1.div_euclid(256));
        (self.tile_id(x, y), DVec2::new(-256.0 * x as f64, -256.0 * y as f64))
    }

    /// The height of a sample, from whichever tile holds it: a tile's
    /// edge is its neighbour's.
    fn sample(&self, u: i64, v: i64) -> f64 {
        let side = 256;
        let (x, i) = (u.div_euclid(side), u.rem_euclid(side));
        let (y, j) = (v.div_euclid(side), v.rem_euclid(side));
        for (dx, dy) in [(0, 0), (-1, 0), (0, -1), (-1, -1)] {
            if (dx == -1 && i != 0) || (dy == -1 && j != 0) {
                continue;
            }
            if let Some(tile) = self.tile(x + dx, y + dy) {
                return tile.at((i - dx * side) as usize, (j - dy * side) as usize);
            }
        }
        panic!("no terrain tile of level {} at lattice {u}, {v}: checked before", self.level)
    }

    /// The finest ground at a point of the lattice, on the triangles it
    /// is drawn with.
    fn height(&self, p: DVec2) -> f64 {
        let (i, j) = (p.x.floor() as i64, p.y.floor() as i64);
        on_triangles(p - DVec2::new(i as f64, j as f64), |di, dj| self.sample(i + di, j + dj))
    }
}

/// A value at `f` (0 to 1 each way) of a cell whose corners have
/// `at(di, dj)`, on its two triangles split south-west to north-east.
fn on_triangles(f: DVec2, at: impl Fn(i64, i64) -> f64) -> f64 {
    let (sw, ne) = (at(0, 0), at(1, 1));
    if f.x >= f.y {
        let se = at(1, 0);
        sw + f.x * (se - sw) + f.y * (ne - se)
    } else {
        let nw = at(0, 1);
        sw + f.y * (nw - sw) + f.x * (ne - nw)
    }
}

/// The normals of a tile's samples as the page draws them
/// (`app/src/terrain_view.rs`): east across north, from the samples
/// either side, or one side at the tile's edge.
struct Normals {
    positions: Vec<DVec3>,
}

impl Normals {
    fn new(tile: Arc<Tile>) -> Normals {
        let positions = (0..257 * 257)
            .map(|n| {
                let (i, j) = (n % 257, n / 257);
                let (lat, lon) = tile.id.sample_position(i, j);
                geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, tile.at(i, j)))
            })
            .collect();
        Normals { positions }
    }

    fn at(&self, i: usize, j: usize) -> DVec3 {
        let p = |i: usize, j: usize| self.positions[j * 257 + i];
        let east = p((i + 1).min(256), j) - p(i.saturating_sub(1), j);
        let north = p(i, (j + 1).min(256)) - p(i, j.saturating_sub(1));
        east.cross(north).normalize_or_zero()
    }

    /// At a point of the tile, 0 to 256 each way, as the triangles
    /// interpolate it.
    fn interpolated(&self, local: DVec2) -> DVec3 {
        let (i, j) = ((local.x.floor() as i64).clamp(0, 255), (local.y.floor() as i64).clamp(0, 255));
        let f = local - DVec2::new(i as f64, j as f64);
        let n = |di: i64, dj: i64| self.at((i + di) as usize, (j + dj) as usize);
        let component = |c: usize| on_triangles(f, |di, dj| n(di, dj)[c]);
        DVec3::new(component(0), component(1), component(2)).normalize_or_zero()
    }
}

/// What a vertex of a piece is on: where it is pushed from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum On {
    Inside,
    /// A ring's corner, or a mark's.
    Corner(u32, u32),
    /// A ring's side from that corner to the next, or a mark's.
    Side(u32, u32),
}

/// A corner of a piece: where it is on the lattice, what it is on, and
/// whether the side from it to the next corner is an outline's.
#[derive(Clone, Copy, Debug)]
struct Point {
    uv: DVec2,
    on: On,
    next: On,
    /// The segment as first given that the side from it to the next
    /// corner lies on, ends in order; none for the side itself.
    seg: Option<[DVec2; 2]>,
}

/// A triangle of a lattice of `stride` cells: the cell `(a, b)` in
/// strides, its lower triangle (south-east of the diagonal) or upper.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Cell {
    a: i64,
    b: i64,
    upper: bool,
}

impl Cell {
    fn corners(&self, stride: i64) -> [(i64, i64); 3] {
        let (a, b, s) = (self.a * stride, self.b * stride, stride);
        if self.upper { [(a, b), (a + s, b + s), (a, b + s)] } else { [(a, b), (a + s, b), (a + s, b + s)] }
    }
}

/// A segment's ends in order, whichever way it was given.
fn ordered(a: DVec2, b: DVec2) -> [DVec2; 2] {
    if (a.x, a.y) <= (b.x, b.y) { [a, b] } else { [b, a] }
}

/// Clips a polygon to the half-plane left of `a -> b`. Where a side
/// crosses the line, the point is worked out from the segment the side
/// was first given on and the line, both ends in order: pieces either
/// side of a line, clipped in any order, have the same point to the
/// last bit.
fn clip(poly: &[Point], a: DVec2, b: DVec2) -> Vec<Point> {
    let mut out = Vec::with_capacity(poly.len() + 1);
    let line = Line::new(a, b);
    for n in 0..poly.len() {
        line.edge(poly[n], poly[(n + 1) % poly.len()], &mut out);
    }
    out
}

/// A line `clip` clips to, with what each side of a polygon needs of it.
struct Line {
    a: DVec2,
    e: DVec2,
    ends: [DVec2; 2],
}

impl Line {
    fn new(a: DVec2, b: DVec2) -> Line {
        Line { a, e: b - a, ends: ordered(a, b) }
    }

    fn side(&self, p: DVec2) -> f64 {
        self.e.perp_dot(p - self.a)
    }

    /// What `clip` adds to its polygon for the side from `cur` to `nxt`.
    fn edge(&self, cur: Point, nxt: Point, out: &mut Vec<Point>) {
        let (ci, ni) = (self.side(cur.uv) >= 0.0, self.side(nxt.uv) >= 0.0);
        let [la, lb] = self.ends;
        let line = lb - la;
        let segment = cur.seg.unwrap_or_else(|| ordered(cur.uv, nxt.uv));
        let cross = || {
            let [p, q] = segment;
            let (sp, sq) = (line.perp_dot(p - la), line.perp_dot(q - la));
            let t = sp / (sp - sq);
            let on = match cur.next {
                On::Side(r, i) => On::Side(r, i),
                _ => On::Inside,
            };
            (p + (q - p) * t, on)
        };
        if ci && ni {
            out.push(nxt);
        } else if ci && !ni {
            let (uv, on) = cross();
            out.push(Point { uv, on, next: On::Inside, seg: Some([la, lb]) });
        } else if !ci && ni {
            let (uv, on) = cross();
            out.push(Point { uv, on, next: cur.next, seg: Some(segment) });
            out.push(nxt);
        }
    }
}

/// A polygon `clip_runs` clips: runs of its corners in order, some a
/// ring's own with a box that holds them, some made by a clip.
#[derive(Clone)]
enum Run<'a> {
    Ring(&'a [Point], DVec2, DVec2),
    Made(Vec<Point>),
}

impl Run<'_> {
    fn points(&self) -> &[Point] {
        match self {
            Run::Ring(points, ..) => points,
            Run::Made(points) => points,
        }
    }
}

/// A ring as runs of 32 corners, each with its box.
fn runs(ring: &[Point]) -> Vec<Run<'_>> {
    ring.chunks(32)
        .map(|chunk| {
            let (lo, hi) = chunk.iter().fold((DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)), |(lo, hi), p| (lo.min(p.uv), hi.max(p.uv)));
            Run::Ring(chunk, lo, hi)
        })
        .collect()
}

/// `clip`, to the corner, of the polygon `runs` make, without looking at
/// each corner of a run whose box is wholly on one side of the line,
/// with a margin a million times what rounding can move a corner's side
/// by: wholly outside, its own sides add nothing; wholly inside, they
/// add its corners after the first, as they are. So a ring of thousands
/// of corners clipped to a small triangle costs its runs, not its
/// corners.
fn clip_runs<'a>(runs: &[Run<'a>], a: DVec2, b: DVec2) -> Vec<Run<'a>> {
    let line = Line::new(a, b);
    let margin = 1e-6 * line.e.length();
    let nonempty: Vec<usize> = (0..runs.len()).filter(|&k| !runs[k].points().is_empty()).collect();
    let mut out: Vec<Run<'a>> = Vec::new();
    let mut made: Vec<Point> = Vec::new();
    for (at, &k) in nonempty.iter().enumerate() {
        let points = runs[k].points();
        let next = runs[nonempty[(at + 1) % nonempty.len()]].points()[0];
        let last = points[points.len() - 1];
        let pointwise = |made: &mut Vec<Point>| {
            for n in 0..points.len() {
                line.edge(points[n], if n + 1 < points.len() { points[n + 1] } else { next }, made);
            }
        };
        match &runs[k] {
            Run::Ring(points, lo, hi) => {
                let corners = [*lo, DVec2::new(hi.x, lo.y), *hi, DVec2::new(lo.x, hi.y)].map(|c| line.side(c));
                let (least, most) = corners.iter().fold((f64::MAX, f64::MIN), |(l, m), s| (l.min(*s), m.max(*s)));
                if most < -margin {
                    line.edge(last, next, &mut made);
                } else if least > margin {
                    if points.len() > 1 {
                        if !made.is_empty() {
                            out.push(Run::Made(std::mem::take(&mut made)));
                        }
                        out.push(Run::Ring(&points[1..], *lo, *hi));
                    }
                    line.edge(last, next, &mut made);
                } else {
                    pointwise(&mut made);
                }
            }
            Run::Made(_) => pointwise(&mut made),
        }
    }
    if !made.is_empty() {
        out.push(Run::Made(made));
    }
    out
}

/// A ring clipped to a triangle of the lattice: `clip` by its three
/// sides, by runs.
fn clip_ring(ring: &[Run<'_>], c: [DVec2; 3]) -> Vec<Point> {
    clip_runs(&clip_runs(&clip_runs(ring, c[0], c[1]), c[1], c[2]), c[2], c[0]).iter().flat_map(|run| run.points().iter().copied()).collect()
}

/// Clips paint to the half-plane left of `a -> b`, as `clip` does, but
/// for lines the piece may already lie along: a mark's side on the
/// pavement's edge, a piece's side on a line of the lattice. A corner
/// within a billionth of a cell of the line is inside, and a crossing is
/// worked out from the side's own ends, so it is on the side: `clip`
/// takes it from the segment the side was first given on, which along
/// the line is any point of it. Pieces either side of a line have the
/// same crossings to the last bit: the line and the side are taken with
/// their ends in order.
fn clip_paint(poly: &[Point], a: DVec2, b: DVec2) -> Vec<Point> {
    let [la, lb] = ordered(a, b);
    let line = lb - la;
    let sign = if [la, lb] == [a, b] { 1.0 } else { -1.0 };
    let raw = |p: DVec2| line.perp_dot(p - la);
    let inside = |p: DVec2| sign * raw(p) >= -1e-9 * line.length();
    let mut out = Vec::with_capacity(poly.len() + 1);
    for n in 0..poly.len() {
        let (cur, nxt) = (poly[n], poly[(n + 1) % poly.len()]);
        let (ci, ni) = (inside(cur.uv), inside(nxt.uv));
        let cross = || {
            let [p, q] = ordered(cur.uv, nxt.uv);
            let (sp, sq) = (raw(p), raw(q));
            let t = if sp == sq { 0.5 } else { (sp / (sp - sq)).clamp(0.0, 1.0) };
            let on = match cur.next {
                On::Side(r, i) => On::Side(r, i),
                _ => On::Inside,
            };
            (p + (q - p) * t, on)
        };
        if ci && ni {
            out.push(nxt);
        } else if ci && !ni {
            let (uv, on) = cross();
            out.push(Point { uv, on, next: On::Inside, seg: None });
        } else if !ci && ni {
            let (uv, on) = cross();
            out.push(Point { uv, on, next: cur.next, seg: None });
            out.push(nxt);
        }
    }
    out
}

fn polygon_area(points: &[Point]) -> f64 {
    (0..points.len()).map(|n| points[n].uv.perp_dot(points[(n + 1) % points.len()].uv)).sum::<f64>() / 2.0
}

/// A convex polygon cut along a lattice of `stride` cells: the pieces,
/// each in one triangle of the lattice.
fn cut(poly: &[Point], stride: i64) -> Vec<(Cell, Vec<Point>)> {
    let s = stride as f64;
    let (lo, hi) = poly.iter().fold((DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)), |(lo, hi), p| (lo.min(p.uv), hi.max(p.uv)));
    let mut out = Vec::new();
    for b in (lo.y / s).floor() as i64..=((hi.y / s).ceil() as i64 - 1).max((lo.y / s).floor() as i64) {
        // The polygon within the row, then within each cell of it.
        let (y0, y1) = (b as f64 * s, (b + 1) as f64 * s);
        let row = clip(&clip(poly, DVec2::new(0.0, y0), DVec2::new(1.0, y0)), DVec2::new(1.0, y1), DVec2::new(0.0, y1));
        if row.len() < 3 {
            continue;
        }
        let (rlo, rhi) = row.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.uv.x), hi.max(p.uv.x)));
        for a in (rlo / s).floor() as i64..=((rhi / s).ceil() as i64 - 1).max((rlo / s).floor() as i64) {
            let (x0, x1) = (a as f64 * s, (a + 1) as f64 * s);
            let cell = clip(&clip(&row, DVec2::new(x0, 1.0), DVec2::new(x0, 0.0)), DVec2::new(x1, 0.0), DVec2::new(x1, 1.0));
            if cell.len() < 3 {
                continue;
            }
            // The diagonal from south-west to north-east: south-east of
            // it is the lower triangle.
            let (sw, ne) = (DVec2::new(x0, y0), DVec2::new(x1, y1));
            let lower = clip(&cell, ne, sw);
            let upper = clip(&cell, sw, ne);
            for (piece, upper) in [(lower, false), (upper, true)] {
                if piece.len() >= 3 && polygon_area(&piece) > 1e-12 * s * s {
                    out.push((Cell { a, b, upper }, piece));
                }
            }
        }
    }
    out
}

/// A side of an outline, in the plan: from `a` to `b`, the pavement on
/// its left (`inward`); how far across the pavement to the side facing
/// it, and to the next pavement outwards.
#[derive(Clone, Copy, Debug)]
struct Side {
    a: DVec2,
    b: DVec2,
    inward: DVec2,
    across: f64,
    gap: f64,
}

/// The sides of a level's outlines, filed in square buckets for finding
/// those near a point and those a ray crosses.
struct Sides {
    sides: Vec<Side>,
    /// The first side of each ring, and how many it has.
    rings: Vec<(usize, usize)>,
    bucket: f64,
    lo: DVec2,
    columns: i64,
    rows: i64,
    buckets: Vec<Vec<u32>>,
}

impl Sides {
    fn new(rings: &[Vec<[f64; 2]>]) -> Sides {
        let mut sides = Vec::new();
        let mut starts = Vec::new();
        for ring in rings {
            starts.push((sides.len(), ring.len()));
            for n in 0..ring.len() {
                let (a, b) = (DVec2::from_array(ring[n]), DVec2::from_array(ring[(n + 1) % ring.len()]));
                let inward = (b - a).perp().normalize_or_zero();
                sides.push(Side { a, b, inward, across: FAR as f64, gap: FAR as f64 });
            }
        }
        let (lo, hi) = sides.iter().fold((DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)), |(lo, hi), s| (lo.min(s.a).min(s.b), hi.max(s.a).max(s.b)));
        let bucket = 16.0;
        let lo = lo - DVec2::splat(bucket);
        let columns = (((hi.x - lo.x) / bucket).ceil() as i64 + 2).max(1);
        let rows = (((hi.y - lo.y) / bucket).ceil() as i64 + 2).max(1);
        let mut buckets = vec![Vec::new(); (columns * rows) as usize];
        for (n, s) in sides.iter().enumerate() {
            let (slo, shi) = (s.a.min(s.b), s.a.max(s.b));
            for r in ((slo.y - lo.y) / bucket) as i64..=((shi.y - lo.y) / bucket) as i64 {
                for c in ((slo.x - lo.x) / bucket) as i64..=((shi.x - lo.x) / bucket) as i64 {
                    buckets[(r * columns + c) as usize].push(n as u32);
                }
            }
        }
        let mut out = Sides { sides, rings: starts, bucket, lo, columns, rows, buckets };
        // How far across, and out, from each side's middle.
        let measured: Vec<(f64, f64)> = laps::parallel::map(&out.sides, |n, s| {
            let middle = (s.a + s.b) / 2.0;
            (out.ray(middle, s.inward, n).unwrap_or(FAR as f64), out.ray(middle, -s.inward, n).unwrap_or(FAR as f64))
        });
        for (side, (across, gap)) in out.sides.iter_mut().zip(measured) {
            side.across = across;
            side.gap = gap;
        }
        out
    }

    fn bucket_of(&self, p: DVec2) -> (i64, i64) {
        (((p.x - self.lo.x) / self.bucket).floor() as i64, ((p.y - self.lo.y) / self.bucket).floor() as i64)
    }

    fn in_bucket(&self, c: i64, r: i64) -> &[u32] {
        if c < 0 || r < 0 || c >= self.columns || r >= self.rows {
            return &[];
        }
        &self.buckets[(r * self.columns + c) as usize]
    }

    /// How far from `from` along `dir` the first other side is, up to
    /// `REACH * 4`.
    fn ray(&self, from: DVec2, dir: DVec2, own: usize) -> Option<f64> {
        self.hit(from, dir, own).map(|(d, _)| d)
    }

    /// How far along `dir` the first other side is, and which.
    fn hit(&self, from: DVec2, dir: DVec2, own: usize) -> Option<(f64, usize)> {
        let reach = REACH * 4.0;
        let step = self.bucket / 2.0;
        let mut best: Option<(f64, usize)> = None;
        let mut seen = (i64::MIN, i64::MIN);
        let mut d = 0.0;
        while d <= reach && best.is_none_or(|(b, _)| b > d - self.bucket) {
            let (c, r) = self.bucket_of(from + dir * d);
            if (c, r) != seen {
                seen = (c, r);
                for &n in self.in_bucket(c, r) {
                    if n as usize == own {
                        continue;
                    }
                    let s = &self.sides[n as usize];
                    let e = s.b - s.a;
                    let denominator = dir.perp_dot(e);
                    if denominator.abs() < 1e-12 {
                        continue;
                    }
                    let t = (s.a - from).perp_dot(e) / denominator;
                    let u = (s.a - from).perp_dot(dir) / denominator;
                    if t > 1e-6 && (0.0..=1.0).contains(&u) && best.is_none_or(|(b, _)| t < b) {
                        best = Some((t, n as usize));
                    }
                }
            }
            d += step;
        }
        best
    }

    fn distance(&self, n: usize, p: DVec2) -> f64 {
        let s = &self.sides[n];
        let e = s.b - s.a;
        let t = ((p - s.a).dot(e) / e.length_squared().max(1e-18)).clamp(0.0, 1.0);
        p.distance(s.a + e * t)
    }

    /// The sides before and after side `n` in its ring.
    fn around(&self, n: usize) -> (usize, usize) {
        let (first, count) = *self.rings.iter().find(|(first, count)| (*first..first + count).contains(&n)).expect("a side of a ring");
        let k = n - first;
        (first + (k + count - 1) % count, first + (k + 1) % count)
    }

    /// The side the segment `a`, `b` lies on, its ends within `within`
    /// of the side's line and inside its length, running its way.
    fn along(&self, a: DVec2, b: DVec2, within: f64) -> Option<usize> {
        let (c, r) = self.bucket_of((a + b) / 2.0);
        (r - 1..=r + 1).flat_map(|r| (c - 1..=c + 1).map(move |c| (c, r))).flat_map(|(c, r)| self.in_bucket(c, r).iter().copied()).map(|n| n as usize).find(|&n| {
            let side = &self.sides[n];
            let e = side.b - side.a;
            let length = e.length();
            let on = |p: DVec2| {
                let t = (p - side.a).dot(e) / (length * length);
                (-1e-9..=1.0 + 1e-9).contains(&t) && (p - side.a).perp_dot(e).abs() / length < within
            };
            length > 0.0 && on(a) && on(b) && (b - a).dot(e) > 0.0
        })
    }

    /// The ring and corner a side starts at.
    fn tag(&self, n: usize) -> On {
        let r = self.rings.iter().rposition(|(first, _)| *first <= n).expect("a side of a ring");
        On::Side(r as u32, (n - self.rings[r].0) as u32)
    }

    /// The side from corner `i` of ring `r` to the next.
    fn of(&self, r: u32, i: u32) -> usize {
        let (first, count) = self.rings[r as usize];
        first + (i as usize % count)
    }

    /// The side into corner `i` of ring `r`.
    fn before(&self, r: u32, i: u32) -> usize {
        let (first, count) = self.rings[r as usize];
        first + (i as usize + count - 1) % count
    }
}

/// The push that moves each of two sides meeting at a corner outwards
/// by one: their outward normals' mitre, held to twice that.
fn mitre(out1: DVec2, out2: DVec2) -> DVec2 {
    (out1 + out2) / (1.0 + out1.dot(out2)).max(0.5)
}

/// A level's outlines and marks: what it draws.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub areas: Vec<Area>,
    pub marks: Vec<Mark>,
}

impl Drawn {
    pub fn paved(&self, p: DVec2) -> bool {
        self.areas.iter().any(|a| a.contains(p))
    }
}

/// The pairs of rings with sides that cross, the rings' numbers in order.
fn crossing(rings: &[Vec<[f64; 2]>]) -> std::collections::BTreeSet<(usize, usize)> {
    // Sides sorted into squares, so that each is held against those near it.
    const SQUARE: f64 = 16.0;
    let mut squares: HashMap<(i64, i64), Vec<(usize, usize)>> = HashMap::new();
    let ends = |(r, k): (usize, usize)| (DVec2::from_array(rings[r][k]), DVec2::from_array(rings[r][(k + 1) % rings[r].len()]));
    for (r, ring) in rings.iter().enumerate() {
        for k in 0..ring.len() {
            let (a, b) = ends((r, k));
            let (lo, hi) = ((a.min(b) / SQUARE).floor().as_i64vec2(), (a.max(b) / SQUARE).floor().as_i64vec2());
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    squares.entry((x, y)).or_default().push((r, k));
                }
            }
        }
    }
    let apart = |a: DVec2, b: DVec2, p: DVec2, q: DVec2| (b - a).perp_dot(p - a) * (b - a).perp_dot(q - a) < 0.0;
    let mut out = std::collections::BTreeSet::new();
    for sides in squares.values() {
        for (n, &one) in sides.iter().enumerate() {
            for &other in &sides[n + 1..] {
                let ((a, b), (p, q)) = (ends(one), ends(other));
                if apart(a, b, p, q) && apart(p, q, a, b) {
                    out.insert((one.0.min(other.0), one.0.max(other.0)));
                }
            }
        }
    }
    out
}

/// How often the bound of a ring's fit is halved before the ring stays as
/// traced: to a sixteenth, under a lidar cell's width at every level.
const HALVINGS: i32 = 4;

/// Rings fitted by `fit` within `bound`, none crossing another or itself.
/// Each is fitted by itself, so two nearer than the bound can cross: of
/// two that do, one is fitted again within half its bound, the one with
/// the wider bound, or of fewer sides as traced; at last it stays as
/// traced. Rings as traced do not cross.
fn uncrossed(traced: &[&Vec<[f64; 2]>], bound: f64, fit: impl Fn(&[[f64; 2]], f64) -> Vec<[f64; 2]>) -> Vec<Vec<[f64; 2]>> {
    let mut halved = vec![0; traced.len()];
    let mut fitted: Vec<Vec<[f64; 2]>> = traced.iter().map(|ring| fit(ring, bound)).collect();
    loop {
        let mut again: Vec<usize> = crossing(&fitted)
            .into_iter()
            .filter_map(|(a, b)| [a, b].into_iter().filter(|&r| halved[r] <= HALVINGS).min_by_key(|&r| (halved[r], traced[r].len(), r)))
            .collect();
        again.sort_unstable();
        again.dedup();
        if again.is_empty() {
            let kept = halved.iter().filter(|h| **h > 0).count();
            if kept > 0 {
                eprintln!("{kept} of {} outlines fitted closer: they crossed others", fitted.len());
            }
            return fitted;
        }
        for r in again {
            halved[r] += 1;
            fitted[r] = if halved[r] > HALVINGS { traced[r].clone() } else { fit(traced[r], bound / 2f64.powi(halved[r])) };
        }
    }
}

/// What a level of tolerance `tolerance` draws of `pavement`.
pub fn drawn(pavement: &Pavement, tolerance: f64, finest: bool) -> Drawn {
    let marks: Vec<Mark> = pavement.marks.iter().filter(|m| finest || m.longer() >= tolerance).copied().collect();
    // Each level's outlines fitted within what the survey knows of them,
    // and a coarser level's within half its tolerance where that is more.
    let bound = if finest { TRACED } else { TRACED.max(tolerance / 2.0) };
    let fit = |ring: &[[f64; 2]], bound: f64| -> Vec<[f64; 2]> {
        let points: Vec<DVec2> = ring.iter().map(|p| DVec2::from_array(*p)).collect();
        fitted(&points, bound).iter().map(|p| p.to_array()).collect()
    };
    // Whether a level draws a ring: a coarser one, if it is no smaller
    // than a square of the tolerance.
    let drawn = |ring: &[[f64; 2]]| {
        let kept = fit(ring, bound);
        kept.len() >= 3 && (finest || (twice_area(&kept).abs() / 2.0 >= tolerance * tolerance && twice_area(&kept).signum() == twice_area(ring).signum()))
    };
    let shaped = |area: &Area| {
        let rings: Vec<&Vec<[f64; 2]>> = std::iter::once(&area.outline).chain(area.holes.iter().filter(|h| drawn(h))).collect();
        let mut rings = uncrossed(&rings, bound, fit).into_iter();
        Area { kind: area.kind, outline: rings.next().expect("the outline"), holes: rings.collect() }
    };
    let areas: Vec<Area> = if finest || tolerance < OPENED_FROM {
        pavement.areas.iter().filter(|area| drawn(&area.outline)).map(shaped).collect()
    } else {
        // An outline too small to be fitted stays as the raster has it.
        opened(pavement, tolerance)
            .into_iter()
            .map(|area| if drawn(&area.outline) { shaped(&area) } else { Area { holes: Vec::new(), ..area } })
            .collect()
    };
    Drawn { areas, marks }
}

/// The areas without what is narrower than `tolerance`: each kind's on
/// a raster of a quarter of it, less what an opening of all of them by
/// half of it takes away, traced.
fn opened(pavement: &Pavement, tolerance: f64) -> Vec<Area> {
    let cell = tolerance / 4.0;
    let [w, s, e, n] = pavement.bounds();
    let margin = 2.0 * tolerance;
    let lo = DVec2::new(w - margin, s - margin);
    let columns = ((e - w + 2.0 * margin) / cell).ceil() as usize;
    let rows = ((n - s + 2.0 * margin) / cell).ceil() as usize;
    // Each kind's raster, by the crossings of each row's middle.
    let raster = |areas: &[&Area]| -> Vec<bool> {
        let mut cells = vec![false; columns * rows];
        for r in 0..rows {
            let y = lo.y + (r as f64 + 0.5) * cell;
            let mut crossings: Vec<f64> = Vec::new();
            for area in areas {
                for ring in area.rings() {
                    for k in 0..ring.len() {
                        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                        if (a[1] > y) != (b[1] > y) {
                            crossings.push(a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                        }
                    }
                }
            }
            crossings.sort_by(f64::total_cmp);
            for pair in crossings.chunks_exact(2) {
                let from = (((pair[0] - lo.x) / cell - 0.5).ceil().max(0.0)) as usize;
                let to = (((pair[1] - lo.x) / cell - 0.5).floor()) as i64;
                for c in from..=(to.max(-1) as usize).min(columns - 1) {
                    if to >= 0 {
                        cells[r * columns + c] = true;
                    }
                }
            }
        }
        cells
    };
    let all: Vec<&Area> = pavement.areas.iter().collect();
    let union = raster(&all);
    let radius = (tolerance / 2.0 / cell).round() as i64;
    let disc: Vec<(i64, i64)> = (-radius..=radius).flat_map(|dy| (-radius..=radius).map(move |dx| (dx, dy))).filter(|(dx, dy)| dx * dx + dy * dy <= radius * radius).collect();
    let get = |cells: &[bool], c: i64, r: i64| c >= 0 && r >= 0 && (c as usize) < columns && (r as usize) < rows && cells[r as usize * columns + c as usize];
    let morph = |cells: &[bool], erode: bool| -> Vec<bool> {
        (0..rows * columns)
            .map(|k| {
                let (c, r) = ((k % columns) as i64, (k / columns) as i64);
                if erode { disc.iter().all(|(dx, dy)| get(cells, c + dx, r + dy)) } else { disc.iter().any(|(dx, dy)| get(cells, c + dx, r + dy)) }
            })
            .collect()
    };
    let kept = morph(&morph(&union, true), false);
    let mut out = Vec::new();
    for kind in [kind::ASPHALT, kind::CONCRETE] {
        let of: Vec<&Area> = pavement.areas.iter().filter(|a| a.kind == kind).collect();
        if of.is_empty() {
            continue;
        }
        let mine: Vec<bool> = raster(&of).iter().zip(&kept).map(|(a, b)| *a && *b).collect();
        let rings: Vec<Vec<[f64; 2]>> = borders(columns, rows, |c, r| get(&mine, c, r))
            .into_iter()
            .map(|ring| {
                let corner = |&(c, r): &(i64, i64)| lo + DVec2::new(c as f64, r as f64) * cell;
                (0..ring.len()).map(|k| ((corner(&ring[k]) + corner(&ring[(k + 1) % ring.len()])) / 2.0).to_array()).collect()
            })
            .collect();
        let (outer, holes): (Vec<_>, Vec<_>) = rings.into_iter().partition(|ring| twice_area(ring) > 0.0);
        let mut areas: Vec<Area> = outer.into_iter().map(|outline| Area { kind, outline, holes: Vec::new() }).collect();
        areas.sort_by(|a, b| twice_area(&b.outline).total_cmp(&twice_area(&a.outline)));
        for hole in holes {
            let inside = DVec2::from_array(hole[0]);
            if let Some(owner) = areas.iter_mut().rev().find(|a| landmark::airport::inside(&a.outline, inside)) {
                owner.holes.push(hole);
            }
        }
        out.extend(areas);
    }
    out
}

/// A mark as a key: its kind and its corners to the bit.
fn mark_key(mark: &Mark) -> (u8, [[u64; 2]; 4]) {
    (mark.kind, mark.corners.map(|c| c.map(f64::to_bits)))
}

/// Whether a level paves a point, as `Drawn::paved` says, to the bit,
/// but each outline's sides kept by bands of the plan's north so that a
/// point is tested against those that cross its band alone: those are
/// every side the even-odd test (`pavement::inside`) can count, so the
/// parity is the same.
struct PavedIndex {
    areas: usize,
    south: f64,
    band: f64,
    bands: Vec<Vec<(usize, [f64; 2], [f64; 2])>>,
}

impl PavedIndex {
    fn new(drawn: &Drawn) -> PavedIndex {
        let points = drawn.areas.iter().flat_map(|a| a.rings().into_iter().flatten().copied().collect::<Vec<_>>());
        let (south, north) = points.fold((f64::MAX, f64::MIN), |(s, n), p| (s.min(p[1]), n.max(p[1])));
        let band = 8.0;
        let count = if north >= south { ((north - south) / band) as usize + 1 } else { 0 };
        let mut bands = vec![Vec::new(); count];
        for (n, area) in drawn.areas.iter().enumerate() {
            for ring in area.rings() {
                for k in 0..ring.len() {
                    let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                    let lo = ((a[1].min(b[1]) - south) / band).floor().max(0.0) as usize;
                    let hi = (((a[1].max(b[1]) - south) / band).floor() as usize).min(count - 1);
                    for slot in &mut bands[lo..=hi] {
                        slot.push((n, a, b));
                    }
                }
            }
        }
        PavedIndex { areas: drawn.areas.len(), south, band, bands }
    }

    fn paved(&self, p: DVec2) -> bool {
        if self.bands.is_empty() || p.y < self.south {
            return false;
        }
        let Some(sides) = self.bands.get(((p.y - self.south) / self.band) as usize) else { return false };
        let mut odd = vec![false; self.areas];
        for &(n, a, b) in sides {
            if (a[1] > p.y) != (b[1] > p.y) && a[0] + (p.y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) > p.x {
                odd[n] = !odd[n];
            }
        }
        odd.contains(&true)
    }
}

/// A piece of pavement or paint in one triangle of the lattice.
#[derive(Clone)]
struct Piece {
    cell: Cell,
    /// The lattice it is cut along, in cells of the finest: its cell's.
    stride: i64,
    points: Vec<Point>,
    /// The area or mark it is of, and its kind.
    of: Source,
    kind: u8,
    /// The footprint at which it is gone, m; 0 if never.
    fade: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Source {
    Area,
    Mark(usize),
}

/// Makes the levels of an airport's pavement, one for each of
/// `tolerances`, finest first, on the finest ground of `ground`. It gives
/// each level to `done`, with its index, as soon as it is final: once the
/// next level has said whether it is this one (levels that share a file),
/// and the last at the end. What is made of
/// a level, its file, can then be made while the coarser levels are cut.
pub fn pave_with(pavement: &Pavement, ground: &Ground, tolerances: &[f64], done: impl FnMut(usize, &Paving)) -> Result<Vec<Paving>, String> {
    pave_levels(pavement, ground, tolerances, None, done).map(|(out, _)| out)
}

/// One level of `pave_with`, the `k`th of `tolerances`, by itself: a build
/// step of its own (`modeller pave-level`). The level as cut from its
/// own outline, and whether it is the finer level itself, whose file
/// `pave_with` makes this level's mesh (`same_as_finer`): what a step that
/// has every level then decides the files by (`modeller pave-join`).
/// The same level `pave_with` gives, to the byte.
pub fn pave_level(pavement: &Pavement, ground: &Ground, tolerances: &[f64], k: usize) -> Result<(Paving, bool), String> {
    let (mut out, same) = pave_levels(pavement, ground, tolerances, Some(k), |_, _| {})?;
    Ok((out.pop().ok_or("no such level")?, same))
}

/// `pave_with`, or with `only` its one level; and whether that level is
/// the finer level itself.
fn pave_levels(pavement: &Pavement, ground: &Ground, tolerances: &[f64], only: Option<usize>, mut done: impl FnMut(usize, &Paving)) -> Result<(Vec<Paving>, bool), String> {
    let mut only_same = false;
    // The finest ground there is at the pavement: the set's leaf, or
    // finer where a carve asked for it (`tiler fine`), which must then
    // be under all of it.
    let (lat, lon) = pavement.geodetic(DVec2::from_array(pavement.areas.first().map_or([0.0, 0.0], |a| a.outline[0])));
    let level = ground.finest(lat, lon).map_or(ground.leaf_level(), |tile| tile.id.level);
    let start = {
        let id = TileId::containing(level, lat, lon);
        (id.x as i64, id.y as i64)
    };
    let lattice = Lattice { ground, level, cell: TileId::size_at(level) / 256.0, origin: start };
    let plan = &pavement.plan;
    let to_uv = |p: DVec2| {
        let (lat, lon) = pavement.geodetic(p);
        lattice.uv(lat, lon)
    };
    let to_plan = |uv: DVec2| {
        let (lat, lon) = lattice.degrees(uv);
        plan.of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, pavement.height))).truncate()
    };
    // Every tile under the pavement, with a margin, must be there.
    let [w, s, e, n] = pavement.bounds();
    let corners = [to_uv(DVec2::new(w - 50.0, s - 50.0)), to_uv(DVec2::new(e + 50.0, n + 50.0)), to_uv(DVec2::new(w - 50.0, n + 50.0)), to_uv(DVec2::new(e + 50.0, s - 50.0))];
    let (lo, hi) = corners.iter().fold((DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let mut normals: HashMap<TileId, Normals> = HashMap::new();
    for x in (lo.x / 256.0).floor() as i64..=(hi.x / 256.0).floor() as i64 {
        for y in (lo.y / 256.0).floor() as i64..=(hi.y / 256.0).floor() as i64 {
            let tile = lattice.tile(x, y).ok_or(format!("no terrain tile of level {level} at {x}, {y} under the pavement"))?;
            let id = tile.id;
            normals.insert(id, Normals::new(tile));
        }
    }
    laps::lap("paving: the ground");

    let finest = tolerances[0];
    // One level by itself needs its own outlines, the finer level's,
    // which it may be, and the next's, which it fades for.
    let needed = |k: usize| only.is_none_or(|only| k + 1 >= only && k <= only + 1);
    let levels: Vec<Drawn> = tolerances
        .iter()
        .enumerate()
        .map(|(k, &t)| if needed(k) { drawn(pavement, t, k == 0 || t <= finest) } else { Drawn { areas: Vec::new(), marks: Vec::new() } })
        .collect();
    laps::lap("paving: the outlines of each level");
    let east = DVec3::from_array(plan.east);
    let north = DVec3::from_array(plan.north);

    let mut out = Vec::new();
    let rings_of = |drawn: &Drawn| -> Vec<u32> {
        let mut first = Vec::new();
        let mut r = 0u32;
        for area in &drawn.areas {
            first.push(r);
            r += 1 + area.holes.len() as u32;
        }
        first
    };
    let triangulations = Triangulations::default();
    // The last level cut at the finest lattice, as cut, for a level that
    // is the same one (`same_as_finer`).
    let mut finest_cut: Option<Vec<Piece>> = None;
    for (k, &tolerance) in tolerances.iter().enumerate() {
        if only.is_some_and(|only| only != k) {
            continue;
        }
        // A level no coarser lattice than the finest holds to half its
        // tolerance is cut along the finest from its own outline, which
        // is straightened to its own tolerance whatever the ground: the
        // lattice bounds the error in height, the outline the error in
        // plan, and a level is drawn where both are within a pixel. Where
        // its outline and marks are the finer level's too, it is the
        // finer level itself and the finer level takes its mesh: the two
        // are one file (`modeller airport`).
        // The coarsest lattice that holds it, which the level is then
        // cut along, as it was found: no second search.
        // Each stride tried, from 2 to `COARSEST_STRIDE`: the level cut
        // along it, its corners' lifts, and the squares of one cell of it
        // that stray from the finest ground by no more than half the
        // tolerance (`Held`). A square is drawn at the coarsest stride at
        // which its normals hold too, or at which the whole square of
        // `COARSEST_STRIDE` cells about it holds in height (`settled`).
        // So a seawall
        // or a ditch takes a fine lattice where it is and nowhere else.
        // Squares of two strides meet on the coarser one's lines, welded
        // (`mended`). The search stops at the first stride that holds no
        // square.
        let gone_at = tolerances.get(k + 1).copied().unwrap_or(0.0) as f32;
        let bounds = Bounds { height: tolerance / 2.0, normal: NORMAL_ERROR };
        let mut tried: Vec<(i64, Vec<Piece>, Held)> = Vec::new();
        // The finest level is the finest ground itself: no coarser lattice
        // is tried for it.
        let mut stride = if k == 0 { COARSEST_STRIDE * 2 } else { 2 };
        while stride <= COARSEST_STRIDE {
            let pieces = pieces(&levels[k], levels.get(k + 1), gone_at, &rings_of(&levels[k]), stride, &to_uv, &to_plan, &triangulations)?;
            let held = lift(&lattice, &normals, &pieces, stride, bounds);
            if held.squares.is_empty() {
                break;
            }
            tried.push((stride, pieces, held));
            stride *= 2;
        }
        let lifts: HashMap<i64, HashMap<(i64, i64), f64>> = tried.iter_mut().map(|(stride, _, held)| (*stride, std::mem::take(&mut held.lifts))).collect();
        let surface = settled(&lattice, &tried.iter().map(|(stride, _, held)| (*stride, held)).collect::<Vec<_>>(), lifts, bounds);
        let chosen = &surface.chosen;
        let same_as_finer = k > 0 && chosen.is_empty() && levels[k] == levels[k - 1];
        laps::lap("paving: whether a coarser lattice holds the level");
        let drawn = &levels[k];
        let next = levels.get(k + 1);
        let rings: Vec<Vec<[f64; 2]>> = drawn.areas.iter().flat_map(|a| a.rings().into_iter().cloned()).collect();
        let sides = Sides::new(&rings);
        // The ring each area's first ring is, in `sides`.
        let mut ring_of_area = Vec::new();
        let mut r = 0u32;
        for area in &drawn.areas {
            ring_of_area.push(r);
            r += 1 + area.holes.len() as u32;
        }

        // The coarsest lattice whose triangles stray from the finest
        // ground by no more than half the tolerance, once lifted: the one
        // found above, or, for the finest level and one no coarser lattice
        // holds, the finest.
        // The finest lattice, for the chunks no coarser one holds: the
        // finer level's cut, when this level is the finer one, faded for
        // its own next level, or its own.
        let all_coarse = tried.first().is_some_and(|(stride, first, _)| first.iter().all(|p| chosen.contains_key(&p.cell.corners(*stride)[0])));
        let finest_pieces: Vec<Piece> = if all_coarse {
            Vec::new()
        } else {
            let cut = match finest_cut.take() {
                Some(cut) if same_as_finer => cut,
                _ => cut_polygons(drawn, &ring_of_area, 1, &to_uv, &triangulations)?,
            };
            finest_cut = Some(cut.clone());
            fanned(faded(cut, drawn, next, gone_at, &to_plan))
        };
        let mut pieces: Vec<Piece> = finest_pieces.into_iter().filter(|p| !chosen.contains_key(&p.cell.corners(1)[0])).collect();
        let mut by_stride: std::collections::BTreeMap<i64, usize> = std::collections::BTreeMap::from([(1, pieces.len())]);
        for (stride, cut, _) in tried {
            let mine: Vec<Piece> = cut.into_iter().filter(|p| chosen.get(&p.cell.corners(stride)[0]) == Some(&stride)).collect();
            by_stride.insert(stride, mine.len());
            pieces.extend(mine);
        }
        eprintln!("pavement at {tolerance} m: pieces by stride: {by_stride:?}");
        laps::lap("paving: cut, and lifted at each stride tried");
        let mut pieces = mended(pieces);
        laps::lap("paving: mended");
        // A side of a triangle that lies on a side of the outline, to a
        // millimetre, is that side, however it was cut: it has the
        // outline's line and fringe.
        for piece in pieces.iter_mut().filter(|p| matches!(p.of, Source::Area)) {
            for k in 0..piece.points.len() {
                let (a, b) = (to_plan(piece.points[k].uv), to_plan(piece.points[(k + 1) % piece.points.len()].uv));
                if piece.points[k].next == On::Inside {
                    if let Some(n) = sides.along(a, b, 1e-3) {
                        piece.points[k].next = sides.tag(n);
                    }
                }
            }
        }
        laps::lap("paving: cut along the lattice");

        // Each piece's vertices, into its tile's chunk.
        struct Building {
            vertices: Vec<Vertex>,
            seen: HashMap<[u32; Vertex::BYTES / 4], u32>,
            paved: Vec<u32>,
            paint: Vec<u32>,
            origin: DVec3,
        }
        // The lines each triangle's distances are to, from the outline's
        // sides and corners it has, and whether it is inside either pair.
        type Lines = [Option<(DVec2, DVec2, Option<(DVec2, DVec2)>)>; 2];
        let choices: Vec<(Lines, bool, bool)> = laps::parallel::map(&pieces, |_, piece| choose(piece, &sides, &to_plan));
        // A triangle with a side on the outline always has that side's
        // line: what is bare touches the outline at a corner alone, and
        // is not stretched, so it covers what it is.
        let edged_bare = pieces.iter().zip(&choices).filter(|(piece, (_, _, bare))| *bare && piece.points.iter().any(|p| matches!(p.next, On::Side(..)))).count();
        if edged_bare > 0 {
            return Err(format!("pavement at {tolerance} m: {edged_bare} triangles with a side on the outline have no line"));
        }
        // Each piece's polygons: the piece, and for pavement a fringe
        // outside each side of it on the outline, whose outer corners the
        // vertex shader pushes out by a pixel's footprint. The pavement's
        // own triangles are never stretched: one that touches the outline
        // at a corner alone would be stretched into the grass whole.
        let made: Vec<Vec<Vec<Placed>>> = laps::parallel::map(&pieces, |n, piece| {
            let [c0, ..] = piece.cell.corners(piece.stride);
            let (tile, shift) = lattice.tile_of(c0);
            let normals = &normals[&tile];
            let local_of = |uv: DVec2| uv + shift;
            let plan_of = to_plan;
            let (lines, turned_in, _) = choices[n];
            let vertex = |p: &Point, pushed: bool| {
                    let uv = p.uv;
                    let (lat, lon) = lattice.degrees(uv);
                    let h = surface.height(uv);
                    let ecef = geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, h));
                    let at = plan_of(uv);
                    let local = local_of(uv);
                    // Where it is pushed, in the plan, and how far at most.
                    let (push, cap) = match (piece.of, p.next) {
                        // A fringe's outer corner, out square to its side.
                        (Source::Area, On::Side(r, i)) if pushed => {
                            let s = &sides.sides[sides.of(r, i)];
                            (-s.inward, s.gap / 2.0)
                        }
                        (Source::Area, _) => (DVec2::ZERO, 0.0),
                        _ => match (piece.of, p.on) {
                        (Source::Mark(m), On::Corner(_, i)) => {
                            let c = drawn.marks[m].corners.map(DVec2::from_array);
                            let out = |k: usize| -(c[(k + 1) % 4] - c[k]).perp().normalize_or_zero();
                            (mitre(out((i as usize + 3) % 4), out(i as usize)), FAR as f64)
                        }
                        (Source::Mark(m), On::Side(_, i)) => {
                            let c = drawn.marks[m].corners.map(DVec2::from_array);
                            (-(c[(i as usize + 1) % 4] - c[i as usize]).perp().normalize_or_zero(), FAR as f64)
                        }
                        _ => (DVec2::ZERO, 0.0),
                        },
                    };
                    let (edges, slopes) = match piece.of {
                        Source::Mark(m) => {
                            let c = drawn.marks[m].corners.map(DVec2::from_array);
                            let mut edges = [0.0f32; 4];
                            let mut slopes = [0.0f32; 4];
                            for side in 0..4 {
                                let inward = (c[(side + 1) % 4] - c[side]).perp().normalize_or_zero();
                                edges[side] = (at - c[side]).dot(inward) as f32;
                                slopes[side] = inward.dot(push) as f32;
                            }
                            (edges, slopes)
                        }
                        Source::Area => {
                            let mut edges = [FAR; 4];
                            let mut slopes = [0.0f32; 4];
                            for (slot, line) in lines.iter().enumerate() {
                                if let Some((a, inward, facing)) = line {
                                    edges[slot] = ((at - *a).dot(*inward) as f32).min(FAR);
                                    slopes[slot] = inward.dot(push) as f32;
                                    if let Some((b, across)) = facing {
                                        edges[slot + 2] = ((at - *b).dot(*across) as f32).min(FAR);
                                        slopes[slot + 2] = across.dot(push) as f32;
                                    }
                                }
                            }
                            (edges, slopes)
                        }
                    };
                    let normal = normals.interpolated(local);
                    let push3 = east * push.x + north * push.y;
                    placed(
                        Vertex {
                            position: [0.0; 3],
                            grid: [local.x as f32, local.y as f32],
                            normal: normal.as_vec3().to_array(),
                            push: push3.as_vec3().to_array(),
                            slopes,
                            edges,
                            kind: piece.kind,
                            fade: piece.fade,
                            cap: cap.min(FAR as f64) as f32,
                            union: turned_in,
                        },
                        ecef,
                    )
            };
            let mut polygons = vec![piece.points.iter().map(|p| vertex(p, false)).collect::<Vec<Placed>>()];
            if matches!(piece.of, Source::Area) {
                for k in 0..piece.points.len() {
                    let (a, b) = (piece.points[k], piece.points[(k + 1) % piece.points.len()]);
                    if let On::Side(..) = a.next {
                        // Both outer corners pushed square to this side.
                        let b_out = Point { next: a.next, ..b };
                        polygons.push(vec![vertex(&a, false), vertex(&b, false), vertex(&b_out, true), vertex(&a, true)]);
                    }
                }
            }
            polygons
        });
        // Each chunk's pieces, in their order, and the chunk made from them
        // on a thread of its own: a chunk's vertices and triangles depend
        // on its own pieces alone.
        let mut by_tile: HashMap<(TileId, u32), Vec<usize>> = HashMap::new();
        for (n, piece) in pieces.iter().enumerate() {
            by_tile.entry(lattice.chunk_of(piece.cell.corners(piece.stride)[0])).or_default().push(n);
        }
        let mut tiles: Vec<(TileId, u32)> = by_tile.keys().copied().collect();
        tiles.sort();
        let made = &made;
        let chunks: Vec<Chunk> = laps::parallel::map(&tiles, |_, &(tile, block)| {
            let middle = |n: u32| (n * BLOCK + BLOCK / 2) as usize;
            let (lat, lon) = tile.sample_position(middle(block % BLOCKS), middle(block / BLOCKS));
            let mut b = Building { vertices: Vec::new(), seen: HashMap::new(), paved: Vec::new(), paint: Vec::new(), origin: geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, pavement.height)) };
            for &n in &by_tile[&(tile, block)] {
                let piece = &pieces[n];
                for vertices in &made[n] {
                    let indices: Vec<u32> = vertices
                        .iter()
                        .map(|v| {
                            let v = Vertex { position: (v.positioned - b.origin).as_vec3().to_array(), ..v.vertex };
                            let mut bytes = Vec::with_capacity(Vertex::BYTES);
                            v.write(&mut bytes);
                            let key: [u32; Vertex::BYTES / 4] = std::array::from_fn(|w| u32::from_le_bytes(bytes[4 * w..4 * w + 4].try_into().unwrap()));
                            let next = b.vertices.len() as u32;
                            *b.seen.entry(key).or_insert_with(|| {
                                b.vertices.push(v);
                                next
                            })
                        })
                        .collect();
                    let into = if matches!(piece.of, Source::Mark(_)) { &mut b.paint } else { &mut b.paved };
                    for t in 1..indices.len() - 1 {
                        let tri = [indices[0], indices[t], indices[t + 1]];
                        if tri[0] != tri[1] && tri[1] != tri[2] && tri[0] != tri[2] {
                            into.extend(tri);
                        }
                    }
                }
            }
            let radius = b.vertices.iter().map(|v| glam::Vec3::from_array(v.position).length() as f64).fold(0.0, f64::max);
            let paint = b.paved.len() as u32;
            let mut indices = b.paved;
            indices.extend(b.paint);
            Chunk { tile, block, origin: b.origin, radius, vertices: b.vertices, indices, paint }
        });
        laps::lap("paving: vertices");
        only_same = same_as_finer;
        if same_as_finer && only.is_none() {
            let finer: &mut Paving = &mut out[k - 1];
            finer.chunks = chunks.clone();
            finer.error = surface.error;
        }
        if k > 0 && only.is_none() {
            done(k - 1, &out[k - 1]);
        }
        out.push(Paving { tolerance, error: surface.error, chunks });
    }
    if let Some(last) = out.last() {
        done(out.len() - 1, last);
    }
    Ok((out, only_same))
}

/// A vertex being made: its attributes, and where it is in ECEF.
struct Placed {
    vertex: Vertex,
    positioned: DVec3,
}

/// A vertex with where it is in ECEF.
fn placed(vertex: Vertex, ecef: DVec3) -> Placed {
    Placed { vertex, positioned: ecef }
}

/// The pavement's triangles with no corner of one on the side of
/// another (a T-junction, where the two need not meet when drawn): a
/// triangle with corners on its sides is the polygon of them all, fanned
/// once from its middle. Cells cut from the area's own triangles have corners on their
/// sides that their neighbours, clipped from the outline, do not.
fn mended(mut pieces: Vec<Piece>) -> Vec<Piece> {
    let key = |p: DVec2| (p.x.to_bits(), p.y.to_bits());
    // Points worked out two ways that are the same within a hundred
    // thousandth of a cell, a tenth of a millimetre at the finest, are
    // one: the first met.
    let mut welded: HashMap<(i64, i64), DVec2> = HashMap::new();
    for piece in pieces.iter_mut().filter(|p| matches!(p.of, Source::Area)) {
        for p in piece.points.iter_mut() {
            let q = ((p.uv.x * 1e5).round() as i64, (p.uv.y * 1e5).round() as i64);
            p.uv = *welded.entry(q).or_insert(p.uv);
        }
    }
    // A side whose ends are both on one side of the outline is that side:
    // the outline runs along a line of the lattice there.
    let along = |on: On| match on {
        On::Side(r, i) => vec![(r, i)],
        On::Corner(r, i) => vec![(r, i), (r, i.wrapping_sub(1))],
        On::Inside => vec![],
    };
    for piece in pieces.iter_mut().filter(|p| matches!(p.of, Source::Area)) {
        for k in 0..piece.points.len() {
            let (a, b) = (piece.points[k], piece.points[(k + 1) % piece.points.len()]);
            if a.next == On::Inside {
                if let Some(&(r, i)) = along(a.on).iter().find(|side| along(b.on).contains(side)) {
                    // Only if it runs the side's way, the pavement on its left.
                    if !matches!((a.on, b.on), (On::Corner(_, x), On::Corner(_, y)) if x == y) {
                        piece.points[k].next = On::Side(r, i);
                    }
                }
            }
        }
    }
    let mut corners: HashMap<(u64, u64), Point> = HashMap::new();
    let mut by_cell: HashMap<(i64, i64), Vec<DVec2>> = HashMap::new();
    for piece in pieces.iter().filter(|p| matches!(p.of, Source::Area)) {
        for p in &piece.points {
            if corners.insert(key(p.uv), Point { next: On::Inside, seg: None, ..*p }).is_none() {
                by_cell.entry((p.uv.x.floor() as i64, p.uv.y.floor() as i64)).or_default().push(p.uv);
            }
        }
    }
    let between = |a: DVec2, b: DVec2| -> Vec<DVec2> {
        let (lo, hi) = (a.min(b), a.max(b));
        let e = b - a;
        let length = e.length_squared();
        let mut found: Vec<(f64, DVec2)> = Vec::new();
        for cy in lo.y.floor() as i64..=hi.y.floor() as i64 {
            for cx in lo.x.floor() as i64..=hi.x.floor() as i64 {
                for &p in by_cell.get(&(cx, cy)).map_or(&[][..], |v| v.as_slice()) {
                    let t = (p - a).dot(e) / length;
                    if t > 1e-9 && t < 1.0 - 1e-9 && e.perp_dot(p - a).abs() / length.sqrt() < 1e-9 {
                        found.push((t, p));
                    }
                }
            }
        }
        found.sort_by(|x, y| x.0.total_cmp(&y.0));
        found.into_iter().map(|(_, p)| p).collect()
    };
    let mut out = Vec::with_capacity(pieces.len());
    for piece in pieces {
        if !matches!(piece.of, Source::Area) {
            out.push(piece);
            continue;
        }
        // Its corners and the others' on its sides, in order round it.
        let mut ring: Vec<Point> = Vec::new();
        let mut cut = false;
        for k in 0..3 {
            let (a, b) = (piece.points[k], piece.points[(k + 1) % 3]);
            ring.push(a);
            for uv in between(a.uv, b.uv) {
                cut = true;
                ring.push(Point { next: a.next, seg: None, ..corners[&key(uv)] });
            }
        }
        if !cut {
            out.push(piece);
            continue;
        }
        // Once, fanned from its middle: each side as it was, cut.
        let middle = Point { uv: ring.iter().map(|p| p.uv).sum::<DVec2>() / ring.len() as f64, on: On::Inside, next: On::Inside, seg: None };
        for k in 0..ring.len() {
            let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
            let points = vec![a, Point { next: On::Inside, ..b }, middle];
            if polygon_area(&points) > 1e-10 {
                out.push(Piece { cell: piece.cell, stride: piece.stride, points, of: piece.of, kind: piece.kind, fade: piece.fade });
            }
        }
    }
    out
}

/// The lines a triangle of pavement is blurred by: the outline's sides
/// it has, and the sides at the outline's corners it has, each with the
/// side facing it across the pavement where the line does not run
/// through the triangle; whether it is inside either pair (a corner
/// where the outline turns in); and whether no line could be found that
/// has it inside, so that it is drawn as the pixels' samples fall.
fn choose(piece: &Piece, sides: &Sides, to_plan: &(dyn Fn(DVec2) -> DVec2 + Sync)) -> ([Option<(DVec2, DVec2, Option<(DVec2, DVec2)>)>; 2], bool, bool) {
    if matches!(piece.of, Source::Mark(_)) {
        return ([None, None], false, false);
    }
    let plans: Vec<DVec2> = piece.points.iter().map(|p| to_plan(p.uv)).collect();
    let middle = plans.iter().sum::<DVec2>() / plans.len() as f64;
    let distance = |n: usize, p: DVec2| (p - sides.sides[n].a).dot(sides.sides[n].inward);
    let cuts = |n: usize| plans.iter().any(|p| distance(n, *p) < -1e-3);
    // Its sides on the outline, then the outline's sides at its corners.
    let mut on_sides: Vec<usize> = piece.points.iter().filter_map(|p| match p.next { On::Side(r, i) => Some(sides.of(r, i)), _ => None }).collect();
    on_sides.dedup();
    let mut at_corners: Vec<usize> = Vec::new();
    for p in &piece.points {
        match p.on {
            On::Corner(r, i) => at_corners.extend([sides.before(r, i), sides.of(r, i)]),
            On::Side(r, i) => at_corners.push(sides.of(r, i)),
            On::Inside => {}
        }
    }
    at_corners.retain(|n| !on_sides.contains(n));
    at_corners.sort_unstable();
    at_corners.dedup();
    if on_sides.is_empty() && at_corners.is_empty() {
        return ([None, None], false, false);
    }
    let convex = |f: usize, c: usize| {
        let (into, out) = if sides.around(f).1 == c { (f, c) } else { (c, f) };
        let (a, b) = (&sides.sides[into], &sides.sides[out]);
        (a.b - a.a).perp_dot(b.b - b.a) >= 0.0
    };
    let adjacent = |f: usize, c: usize| {
        let (before, after) = sides.around(f);
        c == before || c == after
    };
    // The first line: a side it has, or the corner's side nearest it.
    let mut candidates: Vec<usize> = on_sides.iter().chain(&at_corners).copied().collect();
    candidates.sort_by(|&a, &b| {
        let on = |n: usize| !on_sides.contains(&n);
        (on(a), sides.distance(a, middle)).partial_cmp(&(on(b), sides.distance(b, middle))).unwrap()
    });
    let first = candidates[0];
    // Across from it: another side it has that is not beside the first
    // (a strip narrower than the triangle), or the side a ray finds.
    let facing = on_sides
        .iter()
        .copied()
        .find(|&n| n != first && !adjacent(first, n) && sides.sides[n].inward.dot(sides.sides[first].inward) < -0.5)
        .or_else(|| {
            let side = &sides.sides[first];
            let e = side.b - side.a;
            let foot = side.a + e * ((middle - side.a).dot(e) / e.length_squared().max(1e-18)).clamp(0.0, 1.0);
            sides.hit(foot, side.inward, first).map(|(_, f)| f)
        })
        .filter(|&f| !cuts(f));
    // A second line where it has a corner of the first's.
    let second = candidates.iter().copied().find(|&c| c != first && Some(c) != facing && adjacent(first, c));
    let either = second.is_some_and(|c| !convex(first, c));
    let pair = |n: Option<usize>| n.map(|n| (sides.sides[n].a, sides.sides[n].inward, None::<(DVec2, DVec2)>));
    let with_facing = |n: usize| (sides.sides[n].a, sides.sides[n].inward, facing.map(|f| (sides.sides[f].a, sides.sides[f].inward)));
    let inside = |p: DVec2, n: usize, f: Option<usize>| distance(n, p) >= -1e-3 && f.is_none_or(|f| distance(f, p) >= -1e-3);
    let covers = |second: Option<usize>, either: bool| {
        plans.iter().chain(std::iter::once(&middle)).all(|&p| {
            let a = inside(p, first, facing);
            let b = second.is_none_or(|c| inside(p, c, None));
            if either && second.is_some() { a || b } else { a && b }
        })
    };
    if covers(second, either) {
        return ([Some(with_facing(first)), pair(second)], either && second.is_some(), false);
    }
    if covers(None, false) {
        return ([Some(with_facing(first)), None], false, false);
    }
    // A side of the outline it has bounds the pavement: alone, whatever
    // of the triangle lies beyond it (a sliver of the clipping) fades.
    if on_sides.contains(&first) {
        return ([pair(Some(first)), None], false, false);
    }
    // A side it has, or one beside those, alone: the nearest whose line
    // has all of it inside.
    let mut near: Vec<usize> = candidates.iter().flat_map(|&n| {
        let (before, after) = sides.around(n);
        [n, before, after]
    }).collect();
    near.sort_by(|&a, &b| sides.distance(a, middle).total_cmp(&sides.distance(b, middle)));
    if let Some(n) = near.into_iter().find(|&n| !cuts(n)) {
        return ([pair(Some(n)), None], false, false);
    }
    // Where the outline turns in at a corner it has and either side's
    // line runs through it: inside either.
    for p in &piece.points {
        if let On::Corner(r, i) = p.on {
            let (a, b) = (sides.before(r, i), sides.of(r, i));
            if !convex(a, b) && plans.iter().chain(std::iter::once(&middle)).all(|&q| inside(q, a, None) || inside(q, b, None)) {
                return ([pair(Some(a)), pair(Some(b))], true, false);
            }
        }
    }
    ([None, None], false, true)
}

/// The pieces of a level: its areas, then its marks in their order,
/// cut along the lattice of `stride` cells.
fn pieces(
    drawn: &Drawn,
    next: Option<&Drawn>,
    gone_at: f32,
    ring_of_area: &[u32],
    stride: i64,
    to_uv: &(dyn Fn(DVec2) -> DVec2 + Sync),
    to_plan: &(dyn Fn(DVec2) -> DVec2 + Sync),
    triangulations: &Triangulations,
) -> Result<Vec<Piece>, String> {
    let cut = cut_polygons(drawn, ring_of_area, stride, to_uv, triangulations)?;
    Ok(fanned(faded(cut, drawn, next, gone_at, to_plan)))
}

/// A level's pieces once cut (`cut_polygons`): what the next level does
/// not have fades out before it is drawn, a piece of pavement by where
/// its middle is, a mark by whether the next level has it.
fn faded(mut cut: Vec<Piece>, drawn: &Drawn, next: Option<&Drawn>, gone_at: f32, to_plan: &(dyn Fn(DVec2) -> DVec2 + Sync)) -> Vec<Piece> {
    let Some(next) = next else { return cut };
    let index = PavedIndex::new(next);
    let kept: std::collections::HashSet<(u8, [[u64; 2]; 4])> = next.marks.iter().map(mark_key).collect();
    let faded: Vec<bool> = laps::parallel::map(&cut, |_, piece| match piece.of {
        Source::Area => {
            let middle = piece.points.iter().map(|p| p.uv).sum::<DVec2>() / piece.points.len() as f64;
            !index.paved(to_plan(middle))
        }
        Source::Mark(m) => !kept.contains(&mark_key(&drawn.marks[m])),
    });
    for (piece, faded) in cut.iter_mut().zip(faded) {
        if faded {
            piece.fade = gone_at;
        }
    }
    cut
}

/// A level's pavement and paint cut along the lattice of `stride` cells,
/// as polygons, none faded: what `pieces` fades and fans into triangles.
/// The same for every next level, so a level that is the finer one cuts
/// no more than once.
fn cut_polygons(
    drawn: &Drawn,
    ring_of_area: &[u32],
    stride: i64,
    to_uv: &(dyn Fn(DVec2) -> DVec2 + Sync),
    triangulations: &Triangulations,
) -> Result<Vec<Piece>, String> {
    laps::lap("paving: before a cut (lifting the one before)");
    let mut out = Vec::new();
    for (n, area) in drawn.areas.iter().enumerate() {
        out.extend(area_pieces(area, ring_of_area[n], stride, to_uv, triangulations)?);
    }
    eprintln!("cut at stride {stride}: {} pieces of {} areas", out.len(), drawn.areas.len());
    laps::lap("paving pieces: the areas");
    // The triangles of pavement in each triangle of the lattice.
    let whole = (stride * stride) as f64 / 2.0;
    let mut paved_in: HashMap<Cell, Vec<Vec<Point>>> = HashMap::new();
    for piece in &out {
        paved_in.entry(piece.cell).or_default().push(piece.points.clone());
    }
    let marks: Vec<(usize, &Mark)> = drawn.marks.iter().enumerate().collect();
    // Each mark's pieces on a thread, in the marks' order.
    let cut_marks: Vec<Vec<Piece>> = laps::parallel::map(&marks, |_, &(m, mark)| {
        let mut out = Vec::new();
        let corners: Vec<Point> = (0..4).map(|i| Point { uv: to_uv(DVec2::from_array(mark.corners[i])), on: On::Corner(0, i as u32), next: On::Side(0, i as u32), seg: None }).collect();
        let fade = 0.0;
        for (cell, points) in cut(&corners, stride) {
            // Paint is only where there is pavement: the piece clipped
            // to each triangle of pavement in its triangle of the
            // lattice, or kept whole where that is all paved.
            let Some(under) = paved_in.get(&cell) else { continue };
            if under.iter().any(|t| polygon_area(t) >= whole * (1.0 - 1e-9)) {
                out.push(Piece { cell, stride, points, of: Source::Mark(m), kind: mark.kind, fade });
                continue;
            }
            // Each is convex and anticlockwise: a triangle, or one
            // clipped to the lattice.
            for t in under {
                let on = (0..t.len()).fold(points.clone(), |on, k| clip_paint(&on, t[k].uv, t[(k + 1) % t.len()].uv));
                if on.len() >= 3 && polygon_area(&on) > 1e-12 * whole {
                    out.push(Piece { cell, stride, points: on, of: Source::Mark(m), kind: mark.kind, fade });
                }
            }
        }
        out
    });
    out.extend(cut_marks.into_iter().flatten());
    laps::lap("paving pieces: the marks");
    Ok(out)
}

/// Every piece as triangles, each side of each tagged with whether it is
/// an outline's: lines are chosen triangle by triangle.
fn fanned(out: Vec<Piece>) -> Vec<Piece> {
    out
        .into_iter()
        .flat_map(|piece| {
            let n = piece.points.len();
            (1..n - 1)
                .map(|k| {
                    let (a, b, c) = (piece.points[0], piece.points[k], piece.points[k + 1]);
                    let points = vec![
                        Point { next: if k == 1 { a.next } else { On::Inside }, ..a },
                        b,
                        Point { next: if k + 1 == n - 1 { c.next } else { On::Inside }, ..c },
                    ];
                    Piece { cell: piece.cell, stride: piece.stride, points, of: piece.of, kind: piece.kind, fade: piece.fade }
                })
                .filter(|t| polygon_area(&t.points) > 1e-10)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// A point where a ring's side crosses a line of the lattice of `s`
/// cells, from the side's ends in the same order whichever way it was
/// clipped; at a ring's corner, that corner. A corner of the lattice is
/// the corner, exactly.
fn snap(p: &mut Point, rings: &[Vec<Point>], first_ring: u32, s: f64) {
    let near = |v: f64| (v / s - (v / s).round()).abs() < 1e-7;
    match p.on {
        On::Side(r, i) => {
            let ring = &rings[(r - first_ring) as usize];
            let (ia, ib) = (i as usize, (i as usize + 1) % ring.len());
            let (mut a, mut b) = (ring[ia].uv, ring[ib].uv);
            if (b.x, b.y) < (a.x, a.y) {
                std::mem::swap(&mut a, &mut b);
            }
            let d = b - a;
            let at = if near(p.uv.x) && d.x != 0.0 {
                let c = (p.uv.x / s).round() * s;
                let t = (c - a.x) / d.x;
                Some((t, DVec2::new(c, a.y + t * d.y)))
            } else if near(p.uv.y) && d.y != 0.0 {
                let c = (p.uv.y / s).round() * s;
                let t = (c - a.y) / d.y;
                Some((t, DVec2::new(a.x + t * d.x, c)))
            } else if near(p.uv.x - p.uv.y) && d.x != d.y {
                let c = ((p.uv.x - p.uv.y) / s).round() * s;
                let t = (c - (a.x - a.y)) / (d.x - d.y);
                Some((t, a + d * t))
            } else {
                None
            };
            if let Some((t, q)) = at.filter(|(_, q)| q.distance(p.uv) < 1e-6) {
                if t <= 1e-9 || t >= 1.0 - 1e-9 {
                    let k = if (ring[ia].uv - q).length() < (ring[ib].uv - q).length() { ia } else { ib };
                    p.uv = ring[k].uv;
                    p.on = On::Corner(r, k as u32);
                } else {
                    p.uv = q;
                }
            }
        }
        On::Inside => {
            let round = (p.uv / s).round() * s;
            if round.distance(p.uv) < 1e-7 * s {
                p.uv = round;
            }
        }
        On::Corner(..) => {}
    }
}

/// An area cut along the lattice of `stride` cells: a triangle of the
/// lattice it covers whole as itself; one its outline crosses as the
/// area's rings clipped to it (Sutherland and Hodgman, "Reentrant
/// polygon clipping", Communications of the ACM 17(1), 1974), which
/// meet where they cross its sides to the last bit (`clip`),
/// triangulated.
/// Each area's own triangles, as the cells earcut cannot take are cut
/// from (`area_pieces`): the same at every stride a level is tried at,
/// so made once, by the area's first ring and its corners to the bit.
#[derive(Default)]
struct Triangulations {
    made: std::sync::Mutex<HashMap<(u32, Vec<[u64; 2]>), std::sync::Arc<Vec<Vec<Point>>>>>,
}

fn area_pieces(area: &Area, first_ring: u32, stride: i64, to_uv: &(dyn Fn(DVec2) -> DVec2 + Sync), triangulations: &Triangulations) -> Result<Vec<Piece>, String> {
    let s = stride as f64;
    let rings: Vec<Vec<Point>> = area
        .rings()
        .iter()
        .enumerate()
        .map(|(r, ring)| {
            let r = first_ring + r as u32;
            (0..ring.len()).map(|i| Point { uv: to_uv(DVec2::from_array(ring[i])), on: On::Corner(r, i as u32), next: On::Side(r, i as u32), seg: None }).collect()
        })
        .collect();
    // The triangles of the lattice a side of a ring passes through, or
    // near enough to: both of every cell its box touches.
    let mut crossed: Vec<Cell> = Vec::new();
    for ring in &rings {
        for n in 0..ring.len() {
            let (a, b) = (ring[n].uv, ring[(n + 1) % ring.len()].uv);
            let (lo, hi) = (a.min(b), a.max(b));
            for cb in (lo.y / s).floor() as i64..=(hi.y / s).floor() as i64 {
                for ca in (lo.x / s).floor() as i64..=(hi.x / s).floor() as i64 {
                    crossed.push(Cell { a: ca, b: cb, upper: false });
                    crossed.push(Cell { a: ca, b: cb, upper: true });
                }
            }
        }
    }
    crossed.sort_by_key(|c| (c.b, c.a, c.upper));
    crossed.dedup();
    laps::lap("area pieces: the cells crossed");
    let edge: std::collections::HashSet<Cell> = crossed.iter().copied().collect();
    // The rest of the lattice under the area's box: whole where its
    // middle is inside, by the rings crossed on the way from the west.
    let (lo, hi) = rings[0].iter().fold((DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)), |(lo, hi), p| (lo.min(p.uv), hi.max(p.uv)));
    let mut out = Vec::new();
    for cb in (lo.y / s).floor() as i64..=(hi.y / s).floor() as i64 {
        for (upper, third) in [(false, 1.0 / 3.0), (true, 2.0 / 3.0)] {
            let y = (cb as f64 + third) * s;
            let mut crossings: Vec<f64> = Vec::new();
            for ring in &rings {
                for n in 0..ring.len() {
                    let (a, b) = (ring[n].uv, ring[(n + 1) % ring.len()].uv);
                    if (a.y > y) != (b.y > y) {
                        crossings.push(a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x));
                    }
                }
            }
            crossings.sort_by(f64::total_cmp);
            for ca in (lo.x / s).floor() as i64..=(hi.x / s).floor() as i64 {
                let cell = Cell { a: ca, b: cb, upper };
                if edge.contains(&cell) {
                    continue;
                }
                let x = (ca as f64 + if upper { 1.0 / 3.0 } else { 2.0 / 3.0 }) * s;
                if crossings.partition_point(|&c| c < x) % 2 == 1 {
                    let points = cell.corners(stride).map(|(u, v)| Point { uv: DVec2::new(u as f64, v as f64), on: On::Inside, next: On::Inside, seg: None }).to_vec();
                    out.push(Piece { cell, stride, points, of: Source::Area, kind: area.kind, fade: 0.0 });
                }
            }
        }
    }
    laps::lap("area pieces: the cells whole");
    // Each ring's box: a ring whose box does not reach a triangle of the
    // lattice clips to nothing there, and is not clipped.
    let ring_runs: Vec<Vec<Run<'_>>> = rings.iter().map(|ring| runs(ring)).collect();
    let boxes: Vec<(DVec2, DVec2)> = rings.iter().map(|ring| ring.iter().fold((DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)), |(lo, hi), p| (lo.min(p.uv), hi.max(p.uv)))).collect();
    let clipped: Vec<Result<Vec<Vec<Point>>, f64>> = laps::parallel::map(&crossed, |_, cell| {
        let c = cell.corners(stride).map(|(u, v)| DVec2::new(u as f64, v as f64));
        let (clo, chi) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
        let inside: Vec<Vec<Point>> = ring_runs
            .iter()
            .zip(&boxes)
            .map(|(ring, (lo, hi))| {
                if lo.x > chi.x || hi.x < clo.x || lo.y > chi.y || hi.y < clo.y {
                    Vec::new()
                } else {
                    clip_ring(ring, c)
                }
            })
            .collect();
        let area_of = |p: &[Point]| if p.len() >= 3 { polygon_area(p) } else { 0.0 };
        let wanted: f64 = inside.iter().map(|p| area_of(p)).sum();
        let whole = s * s / 2.0;
        if wanted <= 1e-12 * whole {
            return Ok(Vec::new());
        }
        if wanted >= whole * (1.0 - 1e-9) {
            return Ok(vec![c.iter().map(|uv| Point { uv: *uv, on: On::Inside, next: On::Inside, seg: None }).collect()]);
        }
        let outline = &inside[0];
        let holes: Vec<&Vec<Point>> = inside[1..].iter().filter(|h| h.len() >= 3 && area_of(h) < -1e-12 * whole).collect();
        triangulated(outline, &holes).filter(|t| (t.iter().map(|p| polygon_area(p)).sum::<f64>() - wanted).abs() <= 1e-7 * whole).ok_or(wanted)
    });
    // Where the clipped rings touch themselves in a way earcut does not
    // take, the area's own triangles clipped to the cell instead: more
    // pieces, the same pavement.
    laps::lap("area pieces: the cells crossed, clipped");
    let mut failed: HashMap<Cell, f64> = HashMap::new();
    for (cell, made) in crossed.iter().zip(clipped) {
        match made {
            Ok(made) => {
                for points in made {
                    out.push(Piece { cell: *cell, stride, points, of: Source::Area, kind: area.kind, fade: 0.0 });
                }
            }
            Err(wanted) => {
                failed.insert(*cell, wanted);
            }
        }
    }
    if !failed.is_empty() {
        let key = (first_ring, rings.iter().flatten().map(|p| [p.uv.x.to_bits(), p.uv.y.to_bits()]).collect::<Vec<_>>());
        let cached = triangulations.made.lock().expect("not poisoned").get(&key).cloned();
        let tris = match cached {
            Some(tris) => tris,
            None => {
                let mut flat = Vec::new();
                let mut starts = Vec::new();
                let mut points = Vec::new();
                for (r, ring) in rings.iter().enumerate() {
                    if r > 0 {
                        starts.push(flat.len() / 2);
                    }
                    for p in ring {
                        flat.extend([p.uv.x, p.uv.y]);
                        points.push((r, ring.len()));
                    }
                }
                let triangles = earcutr::earcut(&flat, &starts, 2).map_err(|e| format!("triangulating an area of pavement: {e:?}"))?;
                let all: Vec<Point> = rings.iter().flatten().copied().collect();
                // Where each ring starts among all the points: a point's
                // index in its ring is its index less that.
                let first: Vec<usize> = rings.iter().scan(0, |at, ring| {
                    let here = *at;
                    *at += ring.len();
                    Some(here)
                }).collect();
                let index_in_ring = |k: usize| k - first[points[k].0];
                let tris: Vec<Vec<Point>> = triangles
                    .chunks_exact(3)
                    .map(|t| {
                        let follows = |a: usize, b: usize| points[a].0 == points[b].0 && (index_in_ring(a) + 1) % points[a].1 == index_in_ring(b);
                        let side = |a: usize, b: usize| if follows(a, b) { all[a].next } else { On::Inside };
                        let tri = vec![Point { next: side(t[0], t[1]), ..all[t[0]] }, Point { next: side(t[1], t[2]), ..all[t[1]] }, Point { next: side(t[2], t[0]), ..all[t[2]] }];
                        if polygon_area(&tri) < 0.0 {
                            vec![Point { next: side(t[2], t[1]), ..all[t[2]] }, Point { next: side(t[1], t[0]), ..all[t[1]] }, Point { next: side(t[0], t[2]), ..all[t[0]] }]
                        } else {
                            tri
                        }
                    })
                    .collect();
                let tris = std::sync::Arc::new(tris);
                triangulations.made.lock().expect("not poisoned").insert(key, tris.clone());
                tris
            }
        };
        // Each triangle clipped to the failed cells it reaches, on every
        // core; each cell's pieces then in the triangles' order.
        let clipped: Vec<Vec<(Cell, Vec<Point>)>> = laps::parallel::map(&tris[..], |_, tri| {
            let mut out = Vec::new();
            let (tlo, thi) = tri.iter().fold((DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)), |(lo, hi), p| (lo.min(p.uv), hi.max(p.uv)));
            for cb in (tlo.y / s).floor() as i64..=(thi.y / s).floor() as i64 {
                for ca in (tlo.x / s).floor() as i64..=(thi.x / s).floor() as i64 {
                    for upper in [false, true] {
                        let cell = Cell { a: ca, b: cb, upper };
                        if !failed.contains_key(&cell) {
                            continue;
                        }
                        let c = cell.corners(stride).map(|(u, v)| DVec2::new(u as f64, v as f64));
                        let piece = clip(&clip(&clip(tri, c[0], c[1]), c[1], c[2]), c[2], c[0]);
                        if piece.len() >= 3 && polygon_area(&piece) > 1e-12 * s * s {
                            out.push((cell, piece));
                        }
                    }
                }
            }
            out
        });
        let mut got: HashMap<Cell, Vec<Vec<Point>>> = HashMap::new();
        for (cell, piece) in clipped.into_iter().flatten() {
            got.entry(cell).or_default().push(piece);
        }
        let mut cells: Vec<Cell> = failed.keys().copied().collect();
        cells.sort_by_key(|c| (c.b, c.a, c.upper));
        for cell in cells {
            let pieces = got.remove(&cell).unwrap_or_default();
            let made: f64 = pieces.iter().map(|p| polygon_area(p)).sum();
            if (made - failed[&cell]).abs() > 1e-6 * s * s {
                return Err(format!("the pavement in a triangle of the lattice, {cell:?}, comes to {made} square cells of {}", failed[&cell]));
            }
            for points in pieces {
                out.push(Piece { cell, stride, points, of: Source::Area, kind: area.kind, fade: 0.0 });
            }
        }
        eprintln!("{} triangles of the lattice cut from the area's triangles", failed.len());
    }
    laps::lap("area pieces: the failed cells");
    // Where the outline crosses a line of the lattice, the point is
    // worked out once from the side's own ends, whichever piece has it,
    // so that pieces either side share it to the last bit; a crossing at
    // a corner of the outline is that corner.
    for piece in out.iter_mut() {
        for p in piece.points.iter_mut() {
            snap(p, &rings, first_ring, s);
        }
    }
    Ok(out)
}

/// A ring with holes as triangles, anticlockwise, each corner with what
/// it is on and each side with whether it is an outline's.
fn triangulated(outline: &[Point], holes: &[&Vec<Point>]) -> Option<Vec<Vec<Point>>> {
    if outline.len() < 3 {
        return Some(Vec::new());
    }
    let points: Vec<Point> = outline.iter().copied().chain(holes.iter().flat_map(|h| h.iter().copied())).collect();
    let mut place = Vec::new();
    let mut flat = Vec::new();
    let mut starts = Vec::new();
    for (r, list) in std::iter::once(outline).chain(holes.iter().map(|h| h.as_slice())).enumerate() {
        if r > 0 {
            starts.push(flat.len() / 2);
        }
        for (i, p) in list.iter().enumerate() {
            flat.extend([p.uv.x, p.uv.y]);
            place.push((r, i, list.len()));
        }
    }
    let triangles = earcutr::earcut(&flat, &starts, 2).ok()?;
    let follows = |a: usize, b: usize| {
        let ((ra, ia, len), (rb, ib, _)) = (place[a], place[b]);
        ra == rb && (ia + 1) % len == ib
    };
    let mut out = Vec::new();
    for t in triangles.chunks_exact(3) {
        let side = |a: usize, b: usize| if follows(a, b) { points[a].next } else { On::Inside };
        let tri = vec![Point { next: side(t[0], t[1]), ..points[t[0]] }, Point { next: side(t[1], t[2]), ..points[t[1]] }, Point { next: side(t[2], t[0]), ..points[t[2]] }];
        if polygon_area(&tri) >= 0.0 {
            out.push(tri);
        } else {
            out.push(vec![Point { next: side(t[2], t[1]), ..points[t[2]] }, Point { next: side(t[1], t[0]), ..points[t[1]] }, Point { next: side(t[0], t[2]), ..points[t[0]] }]);
        }
    }
    Some(out)
}

/// How far a square of the lattice may stray from the finest ground: in
/// height, m, and its normal, as the length of the difference of unit
/// vectors.
#[derive(Clone, Copy)]
struct Bounds {
    height: f64,
    normal: f64,
}

/// What of a level cut along one lattice holds to the finest ground.
struct Held {
    /// How far each corner of the lattice is lifted, m.
    lifts: HashMap<(i64, i64), f64>,
    /// The squares of one cell that hold in height, by the cell.
    squares: HashMap<(i64, i64), Strays>,
    /// The squares of `COARSEST_STRIDE` cells in which every one holds.
    whole: HashSet<(i64, i64)>,
}

/// How a square that holds in height strays from the finest ground.
struct Strays {
    /// How far above it it is at most, m.
    above: f64,
    /// Whether its normals hold too.
    close: bool,
}

/// The ground a level's pavement is laid on: each cell of the finest
/// lattice drawn at a stride of its own.
struct Surface<'a> {
    lattice: &'a Lattice<'a>,
    /// The stride each cell is drawn at, where that is not the finest.
    chosen: HashMap<(i64, i64), i64>,
    /// How far each corner of each stride's lattice is lifted, m.
    lifts: HashMap<i64, HashMap<(i64, i64), f64>>,
    /// How far above the finest ground it is at most, m.
    error: f64,
}

impl Surface<'_> {
    /// The height at a point as the square a cell is in gives it.
    fn in_square(&self, uv: DVec2, cell: (i64, i64)) -> f64 {
        let Some(&stride) = self.chosen.get(&cell) else {
            return self.lattice.height(uv);
        };
        let lifts = &self.lifts[&stride];
        let c0 = (cell.0.div_euclid(stride) * stride, cell.1.div_euclid(stride) * stride);
        let f = (uv - DVec2::new(c0.0 as f64, c0.1 as f64)) / stride as f64;
        on_triangles(f.clamp(DVec2::ZERO, DVec2::ONE), |di, dj| {
            let (u, v) = (c0.0 + di * stride, c0.1 + dj * stride);
            self.lattice.sample(u, v) + lifts.get(&(u, v)).copied().unwrap_or(0.0)
        })
    }

    /// A point's height: on its square's lattice, lifted as that lattice
    /// is. On the side or corner squares of different lattices share, the
    /// highest of what each square's lattice gives there, so that the two
    /// meet in height as in the plan, the finer square's edge bent up to
    /// the coarser one's side or the coarser side's points raised to the
    /// finer edge. Each square only rises from its own lifted surface,
    /// which is above the finest ground.
    fn height(&self, uv: DVec2) -> f64 {
        touching(uv).map(|cell| self.in_square(uv, cell)).fold(f64::NEG_INFINITY, f64::max)
    }

    /// How far a square's neighbours raise its edge above its own
    /// surface at most, m: the edge is straight between the samples. A
    /// cell of the finest lattice is the ground, and raises none.
    fn raised(&self, (a, b): (i64, i64), stride: i64) -> f64 {
        let (u, v) = (a * stride, b * stride);
        (0..stride)
            .flat_map(|n| [(u + n, v), (u + stride, v + n), (u + stride - n, v + stride), (u, v + stride - n)])
            .map(|(i, j)| DVec2::new(i as f64, j as f64))
            .flat_map(|uv| touching(uv).filter(|cell| self.chosen.contains_key(cell)).map(move |cell| self.in_square(uv, cell) - self.in_square(uv, (u, v))))
            .fold(0.0, f64::max)
    }
}

/// The cells of the finest lattice a point is in or on the side of; one
/// is given more than once where they are fewer than four.
fn touching(uv: DVec2) -> impl Iterator<Item = (i64, i64)> {
    let sides_of = |x: f64| {
        let k = x.round();
        if (x - k).abs() < 1e-6 { [k as i64 - 1, k as i64] } else { [x.floor() as i64; 2] }
    };
    let (across, along) = (sides_of(uv.x), sides_of(uv.y));
    (0..4).map(move |n| (across[n % 2], along[n / 2]))
}

/// The surface of the coarsest squares of `tried`, by stride, finest
/// first, that hold: each by its own slope, or with the whole square of
/// `COARSEST_STRIDE` cells about it. A square whose neighbours raise its
/// edge so far that it would float more than `bounds` lets it is refused,
/// and cut finer, until none is.
fn settled<'a>(lattice: &'a Lattice<'a>, tried: &[(i64, &Held)], lifts: HashMap<i64, HashMap<(i64, i64), f64>>, bounds: Bounds) -> Surface<'a> {
    let mut refused: HashSet<(i64, (i64, i64))> = HashSet::new();
    let mut surface = Surface { lattice, chosen: HashMap::new(), lifts, error: 0.0 };
    loop {
        surface.chosen.clear();
        let mut squares: Vec<(i64, (i64, i64), f64)> = Vec::new();
        for &(stride, held) in tried.iter().rev() {
            for (&(a, b), strays) in &held.squares {
                let corner = (a * stride, b * stride);
                let holds = strays.close || held.whole.contains(&square_of(corner));
                if holds && !surface.chosen.contains_key(&corner) && !refused.contains(&(stride, (a, b))) {
                    surface.chosen.extend((0..stride * stride).map(|n| ((corner.0 + n % stride, corner.1 + n / stride), stride)));
                    squares.push((stride, (a, b), strays.above));
                }
            }
        }
        let floats = laps::parallel::map(&squares, |_, &(stride, square, above)| above + surface.raised(square, stride));
        let before = refused.len();
        refused.extend(squares.iter().zip(&floats).filter(|(_, float)| **float > bounds.height).map(|(&(stride, square, _), _)| (stride, square)));
        if refused.len() == before {
            surface.error = floats.into_iter().fold(0.0, f64::max);
            return surface;
        }
    }
}

/// The square of `COARSEST_STRIDE` cells a cell of the finest lattice is in.
fn square_of((u, v): (i64, i64)) -> (i64, i64) {
    (u.div_euclid(COARSEST_STRIDE), v.div_euclid(COARSEST_STRIDE))
}

/// How far to lift each corner of a lattice of `stride` cells for no
/// square of it that holds within `bounds` to be below the finest ground.
/// A square that cannot hold however it is lifted lifts none of its
/// neighbours' corners.
fn lift(lattice: &Lattice, normals: &HashMap<TileId, Normals>, pieces: &[Piece], stride: i64, bounds: Bounds) -> Held {
    let s = stride as f64;
    let mut in_cell: HashMap<Cell, Vec<&Piece>> = HashMap::new();
    for piece in pieces {
        in_cell.entry(piece.cell).or_default().push(piece);
    }
    let mut cells: Vec<Cell> = in_cell.keys().copied().collect();
    cells.sort_by_key(|c| (c.a, c.b, c.upper));
    // For each cell: the finest ground less the plane through its
    // corners, wherever there is pavement in it: at every sample within
    // a piece, and at each piece's corners, with where in the cell that
    // is; and whether its normals hold.
    let below: Vec<(Vec<(DVec2, f64)>, bool)> = laps::parallel::map(&cells, |_, cell| {
        let [c0, ..] = cell.corners(stride);
        let corner = |di: i64, dj: i64| lattice.sample(c0.0 + di * stride, c0.1 + dj * stride);
        let origin = DVec2::new(c0.0 as f64, c0.1 as f64);
        let plane = |uv: DVec2| on_triangles(((uv - origin) / s).clamp(DVec2::ZERO, DVec2::ONE), corner);
        let mine = &in_cell[cell];
        let covers = |p: DVec2| {
            mine.iter().any(|piece| (0..piece.points.len()).all(|n| (piece.points[(n + 1) % piece.points.len()].uv - piece.points[n].uv).perp_dot(p - piece.points[n].uv) >= -1e-9))
        };
        let (tile, shift) = lattice.tile_of(c0);
        let (normals, base) = (&normals[&tile], origin + shift);
        let normal = |di: i64, dj: i64| normals.at((base.x as i64 + di) as usize, (base.y as i64 + dj) as usize);
        let corners = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| normal(i * stride, j * stride));
        let between = |f: DVec2| DVec3::from_array(std::array::from_fn(|c| on_triangles(f, |i, j| corners[(i + 2 * j) as usize][c])));
        let (mut points, mut turned) = (Vec::new(), 0.0f64);
        let mut at = |uv: DVec2, ground: f64| points.push((((uv - origin) / s).clamp(DVec2::ZERO, DVec2::ONE), ground - plane(uv)));
        for dj in 0..=stride {
            for di in 0..=stride {
                let uv = origin + DVec2::new(di as f64, dj as f64);
                if covers(uv) {
                    at(uv, lattice.sample(c0.0 + di, c0.1 + dj));
                    turned = turned.max(normal(di, dj).distance(between(DVec2::new(di as f64, dj as f64) / s)));
                }
            }
        }
        for piece in mine {
            for p in &piece.points {
                at(p.uv, lattice.height(p.uv));
            }
        }
        (points, turned <= bounds.normal)
    });
    // The most the ground is above each cell's plane, and the least.
    let range: Vec<(f64, f64)> = below.iter().map(|(points, _)| points.iter().fold((0.0, 0.0), |(most, least), &(_, d)| (f64::max(most, d), f64::min(least, d)))).collect();
    let mut squares: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (n, cell) in cells.iter().enumerate() {
        squares.entry((cell.a, cell.b)).or_default().push(n);
    }
    let paved: Vec<(i64, i64)> = squares.keys().copied().collect();
    squares.retain(|_, of| of.iter().all(|&n| range[n].0 - range[n].1 <= bounds.height));
    let mut lifts: HashMap<(i64, i64), f64> = HashMap::new();
    for &n in squares.values().flatten() {
        for corner in cells[n].corners(stride) {
            let l = lifts.entry(corner).or_insert(0.0);
            *l = l.max(range[n].0);
        }
    }
    // How far above the ground a cell is at most, once lifted.
    let above = |n: usize| {
        let (a, b) = (cells[n].a * stride, cells[n].b * stride);
        below[n].0.iter().map(|&(f, d)| on_triangles(f, |di, dj| lifts.get(&(a + di * stride, b + dj * stride)).copied().unwrap_or(0.0)) - d).fold(0.0, f64::max)
    };
    let held: HashMap<(i64, i64), Strays> = squares
        .iter()
        .map(|(&square, of)| (square, Strays { above: of.iter().map(|&n| above(n)).fold(0.0, f64::max), close: of.iter().all(|&n| below[n].1) }))
        .filter(|(_, strays)| strays.above <= bounds.height)
        .collect();
    let around = |&(a, b): &(i64, i64)| square_of((a * stride, b * stride));
    let broken: HashSet<(i64, i64)> = paved.iter().filter(|square| !held.contains_key(square)).map(around).collect();
    let whole = held.keys().map(around).filter(|square| !broken.contains(square)).collect();
    Held { lifts, squares: held, whole }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(lo: f64, hi: f64) -> Vec<Point> {
        [[lo, lo], [hi, lo], [hi, hi], [lo, hi]]
            .iter()
            .enumerate()
            .map(|(i, p)| Point { uv: DVec2::from_array(*p), on: On::Corner(0, i as u32), next: On::Side(0, i as u32), seg: None })
            .collect()
    }

    #[test]
    fn rings_fitted_side_by_side_do_not_cross() {
        // Two islands of grass half a metre apart, the edge between them a
        // staircase in one and bulging into the other's fit.
        let traced = vec![
            vec![[0.0, 0.0], [20.0, 0.0], [20.0, 9.5], [10.0, 9.0], [0.0, 9.5]],
            vec![[0.0, 10.0], [10.0, 9.5], [20.0, 10.0], [20.0, 20.0], [0.0, 20.0]],
        ];
        let rings: Vec<&Vec<[f64; 2]>> = traced.iter().collect();
        // A fit within one metre that puts the first's edge 0.2 m out.
        let fit = |ring: &[[f64; 2]], bound: f64| {
            if ring == traced[0].as_slice() && bound > 0.2 { vec![[0.0, 0.0], [20.0, 0.0], [20.0, 9.5 + bound / 5.0], [0.0, 9.5 + bound / 5.0]] } else { ring.to_vec() }
        };
        let wide: Vec<_> = rings.iter().map(|ring| fit(ring, 1.0)).collect();
        assert_eq!(crossing(&wide).into_iter().collect::<Vec<_>>(), [(0, 1)]);
        assert!(crossing(&uncrossed(&rings, 1.0, fit)).is_empty());
    }

    #[test]
    fn a_cut_tiles_the_polygon_and_keeps_each_piece_in_its_triangle() {
        let poly = square(0.3, 2.6);
        for stride in [1, 2] {
            let pieces = cut(&poly, stride);
            let area: f64 = pieces.iter().map(|(_, p)| polygon_area(p)).sum();
            assert!((area - 2.3 * 2.3).abs() < 1e-12, "stride {stride}: {area}");
            for (cell, piece) in &pieces {
                let c = cell.corners(stride).map(|(u, v)| DVec2::new(u as f64, v as f64));
                for p in piece {
                    for k in 0..3 {
                        assert!((c[(k + 1) % 3] - c[k]).perp_dot(p.uv - c[k]) >= -1e-12, "{cell:?}: {:?} outside", p.uv);
                    }
                }
            }
        }
        // A side of the square crossed by a line of the lattice is cut
        // there, and the point is on that side.
        let pieces = cut(&poly, 1);
        assert!(pieces.iter().flat_map(|(_, p)| p).any(|p| p.uv.distance(DVec2::new(1.0, 0.3)) < 1e-12 && p.on == On::Side(0, 0)));
        // Where pieces meet on a cut, each has the same point, to a
        // nanometre: every corner is a corner of two pieces or more, but
        // for the square's own. (Cut one line after another, a point may
        // differ in its last bit between neighbours.)
        let mut seen: HashMap<(i64, i64), usize> = HashMap::new();
        for p in pieces.iter().flat_map(|(_, p)| p) {
            *seen.entry(((p.uv.x * 1e9).round() as i64, (p.uv.y * 1e9).round() as i64)).or_default() += 1;
        }
        assert_eq!(seen.values().filter(|&&n| n == 1).count(), 2, "only the square's south-east and north-west corners are in one piece");
    }

    #[test]
    fn a_ring_clipped_to_a_triangle_triangulates_to_its_area() {
        // An L in a lattice triangle: rings clipped and triangulated.
        let ring = vec![
            Point { uv: DVec2::new(0.1, 0.05), on: On::Corner(0, 0), next: On::Side(0, 0), seg: None },
            Point { uv: DVec2::new(0.9, 0.05), on: On::Corner(0, 1), next: On::Side(0, 1), seg: None },
            Point { uv: DVec2::new(0.9, 0.5), on: On::Corner(0, 2), next: On::Side(0, 2), seg: None },
            Point { uv: DVec2::new(0.6, 0.5), on: On::Corner(0, 3), next: On::Side(0, 3), seg: None },
            Point { uv: DVec2::new(0.6, 0.2), on: On::Corner(0, 4), next: On::Side(0, 4), seg: None },
        ];
        let lower = Cell { a: 0, b: 0, upper: false }.corners(1).map(|(u, v)| DVec2::new(u as f64, v as f64));
        let clipped = clip(&clip(&clip(&ring, lower[0], lower[1]), lower[1], lower[2]), lower[2], lower[0]);
        let triangles = triangulated(&clipped, &[]).expect("it triangulates");
        let area: f64 = triangles.iter().map(|t| polygon_area(t)).sum();
        assert!((area - polygon_area(&clipped)).abs() < 1e-12);
        assert!(triangles.iter().all(|t| polygon_area(t) >= 0.0));
    }
}
