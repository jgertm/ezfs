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
//! - **Coarser levels** are cut along a coarser lattice of the same
//!   lines, every 2, 4, ... cells, the coarsest whose triangles stray
//!   from the finest ground by no more than half the level's tolerance;
//!   each corner is lifted so that no triangle is below the finest
//!   ground anywhere (`lift`): a coarse level floats on the ground by a
//!   fraction of a pixel where it is drawn, and never sinks into it.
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
//! A vertex on an outline or a mark's side is pushed outwards by a
//! pixel's footprint on the ground by the vertex shader, along `push`,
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
//! Little-endian: `PAV1`, the length of the body once inflated, u32,
//! then the body as raw DEFLATE (RFC 1951):
//!
//! | Bytes | What |
//! |---|---|
//! | 4 | `tolerance`, f32, m |
//! | 4 | `error`, f32: how far above the finest ground the level lies at most, m |
//! | 4 | the number of chunks, u32 |
//! | | for each chunk: |
//! | 12 | the finest terrain tile it is cut from: level, x, y, u32 each |
//! | 24 | `origin`, ECEF, 3 × f64 |
//! | 4 | `radius`, f32: of a sphere about the origin holding every vertex |
//! | 12 | the numbers of vertices and indices, and the first index of the paint, u32 each |
//! | 48 each | vertices: `Vertex::BYTES` |
//! | 4 each | indices, u32 |
//!
//! A vertex, as the page's vertex buffer has it: its position relative
//! to the origin, 3 × f32; where it is in the chunk's tile, east and
//! north, 0 to 256, 2 × f32 (the tile of roads' lattice, `road::grid`);
//! the ground's normal, 3 × i8 / 127 and a byte unused; `push`, the
//! direction of its push in ECEF, 3 × i8 / 63.5 and a byte unused;
//! `slopes`, 4 × i8 / 63.5; the four distances, 4 × f16; and `kind`,
//! `fade`, `cap` and whether the pavement is inside either pair of
//! lines rather than both (at a corner where the outline turns in,
//! 1 or 0), 4 × f16.

use std::collections::HashMap;
use std::sync::Arc;

use glam::{DVec2, DVec3};
use terrain::{Tile, TileId};

use landmark::airport::{borders, simplified};
use landmark::pavement::{Area, Mark, Pavement, kind, twice_area};
use landmark_ground::Ground;

pub const MAGIC: [u8; 4] = *b"PAV1";

/// A distance written where there is no line near: as far as matters.
pub const FAR: f32 = 4096.0;

/// How near a side must be for pavement that does not touch it to be
/// blurred by it, m: a pixel's footprint at a grazing angle.
const REACH: f64 = 256.0;

/// The tolerance from which parts narrower than it are left out of a
/// level: the outline is opened on a raster of a quarter of it.
const OPENED_FROM: f64 = 6.0;

/// The coarsest lattice a level is cut along, in cells of the finest.
const COARSEST_STRIDE: i64 = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub grid: [f32; 2],
    pub normal: [f32; 3],
    pub push: [f32; 3],
    pub slopes: [f32; 4],
    pub edges: [f32; 4],
    pub kind: u8,
    pub fade: f32,
    pub cap: f32,
    /// Whether the pavement is where it is inside either pair of lines,
    /// not both: at a corner where the outline turns in.
    pub union: bool,
}

impl Vertex {
    pub const BYTES: usize = 48;

    fn write(&self, out: &mut Vec<u8>) {
        for v in self.position.iter().chain(&self.grid) {
            out.extend(v.to_le_bytes());
        }
        let byte = |v: f32, scale: f32| ((v * scale).round().clamp(-127.0, 127.0) as i8) as u8;
        out.extend(self.normal.map(|v| byte(v, 127.0)));
        out.push(0);
        out.extend(self.push.map(|v| byte(v, 63.5)));
        out.push(0);
        out.extend(self.slopes.map(|v| byte(v, 63.5)));
        for v in self.edges.iter().chain(&[self.kind as f32, self.fade, self.cap, if self.union { 1.0 } else { 0.0 }]) {
            out.extend(f16_bits(*v).to_le_bytes());
        }
    }

    fn read(b: &[u8]) -> Vertex {
        let f = |n: usize| f32::from_le_bytes(b[4 * n..4 * n + 4].try_into().unwrap());
        let i8s = |at: usize, scale: f32| -> [f32; 4] { std::array::from_fn(|k| b[at + k] as i8 as f32 / scale) };
        let h = |n: usize| f16_value(u16::from_le_bytes(b[32 + 2 * n..34 + 2 * n].try_into().unwrap()));
        let (normal, push, slopes) = (i8s(20, 127.0), i8s(24, 63.5), i8s(28, 63.5));
        Vertex {
            position: [f(0), f(1), f(2)],
            grid: [f(3), f(4)],
            normal: [normal[0], normal[1], normal[2]],
            push: [push[0], push[1], push[2]],
            slopes,
            edges: [h(0), h(1), h(2), h(3)],
            kind: h(4) as u8,
            fade: h(5),
            cap: h(6),
            union: h(7) > 0.5,
        }
    }

    /// What a vertex holds once written and read back.
    pub fn rounded(&self) -> Vertex {
        let mut out = Vec::new();
        self.write(&mut out);
        Vertex::read(&out)
    }
}

/// An IEEE 754 half: what the page's vertex buffer holds. Rounded to
/// nearest, overflowing to the largest finite half.
pub fn f16_bits(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let a = v.abs();
    if a.is_nan() {
        return 0x7e00;
    }
    if a >= 65504.0 {
        return sign | 0x7bff;
    }
    if a < 6.103_515_6e-5 {
        // Subnormal: in units of 2^-24.
        return sign | (a * 16_777_216.0).round() as u16;
    }
    let exponent = ((a.to_bits() >> 23) & 0xff) as i32 - 127;
    let mantissa = a / 2f32.powi(exponent) - 1.0;
    let m = (mantissa * 1024.0).round() as u32;
    let (exponent, m) = if m == 1024 { (exponent + 1, 0) } else { (exponent, m) };
    if exponent > 15 {
        return sign | 0x7bff;
    }
    sign | (((exponent + 15) as u16) << 10) | m as u16
}

pub fn f16_value(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = ((h >> 10) & 0x1f) as i32;
    let m = (h & 0x3ff) as f32;
    sign * match exponent {
        0 => m / 16_777_216.0,
        31 => f32::INFINITY,
        e => (1.0 + m / 1024.0) * 2f32.powi(e - 15),
    }
}

/// The pavement and paint within one tile of the finest terrain.
#[derive(Clone, Debug, PartialEq)]
pub struct Chunk {
    pub tile: TileId,
    pub origin: DVec3,
    pub radius: f64,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// The first index of the paint: pavement before, paint after.
    pub paint: u32,
}

impl Chunk {
    /// The vertices as the page's vertex buffer holds them.
    pub fn vertex_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.vertices.len() * Vertex::BYTES);
        for v in &self.vertices {
            v.write(&mut out);
        }
        out
    }
}

/// One level of an airport's pavement.
#[derive(Clone, Debug, PartialEq)]
pub struct Paving {
    pub tolerance: f64,
    /// How far above the finest ground it lies at most, m.
    pub error: f64,
    pub chunks: Vec<Chunk>,
}

impl Paving {
    pub fn triangles(&self) -> usize {
        self.chunks.iter().map(|c| c.indices.len() / 3).sum()
    }

    fn body(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend((self.tolerance as f32).to_le_bytes());
        out.extend((self.error as f32).to_le_bytes());
        out.extend((self.chunks.len() as u32).to_le_bytes());
        for chunk in &self.chunks {
            for v in [chunk.tile.level as u32, chunk.tile.x, chunk.tile.y] {
                out.extend(v.to_le_bytes());
            }
            for v in chunk.origin.to_array() {
                out.extend(v.to_le_bytes());
            }
            out.extend((chunk.radius as f32).to_le_bytes());
            for v in [chunk.vertices.len() as u32, chunk.indices.len() as u32, chunk.paint] {
                out.extend(v.to_le_bytes());
            }
            out.extend(chunk.vertex_bytes());
            for i in &chunk.indices {
                out.extend(i.to_le_bytes());
            }
        }
        out
    }

    pub fn inflated_size(&self) -> usize {
        self.body().len()
    }

    pub fn encode(&self) -> Vec<u8> {
        let body = self.body();
        let mut out = MAGIC.to_vec();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(miniz_oxide::deflate::compress_to_vec(&body, 9));
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Paving, String> {
        if bytes.len() < 8 || bytes[..4] != MAGIC {
            return Err("not a PAV1 file".into());
        }
        let length = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        let body = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes[8..], length).map_err(|e| format!("inflating: {e}"))?;
        let mut at = 0usize;
        let mut take = |n: usize| -> Result<&[u8], String> {
            let slice = body.get(at..at + n).ok_or("the file ends early")?;
            at += n;
            Ok(slice)
        };
        let u32_ = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap());
        let f32_ = |b: &[u8]| f32::from_le_bytes(b.try_into().unwrap());
        let tolerance = f32_(take(4)?) as f64;
        let error = f32_(take(4)?) as f64;
        let count = u32_(take(4)?);
        let mut chunks = Vec::new();
        for _ in 0..count {
            let (level, x, y) = (u32_(take(4)?), u32_(take(4)?), u32_(take(4)?));
            let origin = DVec3::new(
                f64::from_le_bytes(take(8)?.try_into().unwrap()),
                f64::from_le_bytes(take(8)?.try_into().unwrap()),
                f64::from_le_bytes(take(8)?.try_into().unwrap()),
            );
            let radius = f32_(take(4)?) as f64;
            let (vertices, indices, paint) = (u32_(take(4)?) as usize, u32_(take(4)?) as usize, u32_(take(4)?));
            let raw = take(vertices * Vertex::BYTES)?;
            let vertices: Vec<Vertex> = raw.chunks_exact(Vertex::BYTES).map(Vertex::read).collect();
            let raw = take(indices * 4)?;
            let indices: Vec<u32> = raw.chunks_exact(4).map(u32_).collect();
            if indices.iter().any(|&i| i as usize >= vertices.len()) || paint as usize > indices.len() {
                return Err("an index past the vertices".into());
            }
            chunks.push(Chunk { tile: TileId { level: level as u8, x, y }, origin, radius, vertices, indices, paint });
        }
        Ok(Paving { tolerance, error, chunks })
    }
}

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

/// How many pieces of pavement the lines near them would leave bare
/// somewhere, drawn whole instead: their edges unblurred. Said by
/// `pave`.
static WHOLE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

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

/// Clips a convex polygon to the half-plane left of `a -> b`.
fn clip(poly: &[Point], a: DVec2, b: DVec2) -> Vec<Point> {
    let e = b - a;
    let side = |p: DVec2| e.perp_dot(p - a);
    let mut out = Vec::with_capacity(poly.len() + 1);
    for n in 0..poly.len() {
        let (cur, nxt) = (poly[n], poly[(n + 1) % poly.len()]);
        let (sc, sn) = (side(cur.uv), side(nxt.uv));
        let (ci, ni) = (sc >= 0.0, sn >= 0.0);
        let cross = || {
            // From the lesser end, so that a side two pieces share is
            // cut at the same point by both: to the last bit where they
            // cut it whole, to a few where one cut it before.
            let ((p, sp), (q, sq)) = if (cur.uv.x, cur.uv.y) <= (nxt.uv.x, nxt.uv.y) { ((cur.uv, sc), (nxt.uv, sn)) } else { ((nxt.uv, sn), (cur.uv, sc)) };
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
            out.push(Point { uv, on, next: On::Inside });
        } else if !ci && ni {
            let (uv, on) = cross();
            out.push(Point { uv, on, next: cur.next });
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

    /// The side nearest a point, within `REACH`.
    fn nearest(&self, p: DVec2) -> Option<usize> {
        let (c0, r0) = self.bucket_of(p);
        let mut best: Option<(usize, f64)> = None;
        let rings = (REACH / self.bucket).ceil() as i64;
        for ring in 0..=rings {
            if best.is_some_and(|(_, d)| d < (ring as f64 - 1.0) * self.bucket) {
                break;
            }
            for r in r0 - ring..=r0 + ring {
                for c in c0 - ring..=c0 + ring {
                    if (r - r0).abs() != ring && (c - c0).abs() != ring {
                        continue;
                    }
                    for &n in self.in_bucket(c, r) {
                        let d = self.distance(n as usize, p);
                        if d <= REACH && best.is_none_or(|(_, b)| d < b) {
                            best = Some((n as usize, d));
                        }
                    }
                }
            }
        }
        best.map(|(n, _)| n)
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
#[derive(Clone, Debug)]
pub struct Drawn {
    pub areas: Vec<Area>,
    pub marks: Vec<Mark>,
}

impl Drawn {
    pub fn paved(&self, p: DVec2) -> bool {
        self.areas.iter().any(|a| a.contains(p))
    }
}

/// What a level of tolerance `tolerance` draws of `pavement`.
pub fn drawn(pavement: &Pavement, tolerance: f64, finest: bool) -> Drawn {
    let marks: Vec<Mark> = pavement.marks.iter().filter(|m| finest || m.longer() >= tolerance).copied().collect();
    if finest {
        return Drawn { areas: pavement.areas.clone(), marks };
    }
    let straightened = |ring: &[[f64; 2]]| -> Option<Vec<[f64; 2]>> {
        let points: Vec<DVec2> = ring.iter().map(|p| DVec2::from_array(*p)).collect();
        let kept: Vec<[f64; 2]> = simplified(&points, tolerance / 2.0).iter().map(|p| p.to_array()).collect();
        (kept.len() >= 3 && twice_area(&kept).abs() / 2.0 >= tolerance * tolerance && twice_area(&kept).signum() == twice_area(ring).signum()).then_some(kept)
    };
    let areas: Vec<Area> = if tolerance < OPENED_FROM {
        pavement
            .areas
            .iter()
            .filter_map(|area| {
                let outline = straightened(&area.outline)?;
                Some(Area { kind: area.kind, outline, holes: area.holes.iter().filter_map(|h| straightened(h)).collect() })
            })
            .collect()
    } else {
        opened(pavement, tolerance).into_iter().map(|area| Area { holes: area.holes.iter().filter_map(|h| straightened(h)).collect(), outline: straightened(&area.outline).unwrap_or(area.outline), ..area }).collect()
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

/// A piece of pavement or paint in one triangle of the lattice.
struct Piece {
    cell: Cell,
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
/// `tolerances`, finest first, on the finest ground of `ground`.
pub fn pave(pavement: &Pavement, ground: &Ground, tolerances: &[f64]) -> Result<Vec<Paving>, String> {
    let level = ground.leaf_level();
    let start = {
        let (lat, lon) = pavement.geodetic(DVec2::from_array(pavement.areas.first().map_or([0.0, 0.0], |a| a.outline[0])));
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
    let levels: Vec<Drawn> = tolerances.iter().enumerate().map(|(k, &t)| drawn(pavement, t, k == 0 || t <= finest)).collect();
    laps::lap("paving: the outlines of each level");
    let east = DVec3::from_array(plan.east);
    let north = DVec3::from_array(plan.north);

    let mut out = Vec::new();
    for (k, &tolerance) in tolerances.iter().enumerate() {
        let drawn = &levels[k];
        let next = levels.get(k + 1);
        let gone_at = tolerances.get(k + 1).copied().unwrap_or(0.0) as f32;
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
        // ground by no more than half the tolerance, once lifted.
        let mut stride = if k == 0 { 1 } else { COARSEST_STRIDE };
        let (stride, pieces, lifts, error) = loop {
            let pieces = pieces(drawn, next, gone_at, &ring_of_area, stride, &to_uv, &to_plan)?;
            if stride == 1 {
                break (stride, pieces, HashMap::new(), 0.0);
            }
            let (lifts, error) = lift(&lattice, &pieces, stride);
            if error <= tolerance / 2.0 {
                break (stride, pieces, lifts, error);
            }
            stride /= 2;
        };
        laps::lap("paving: cut along the lattice");

        let height = |uv: DVec2, cell: Cell| -> f64 {
            if stride == 1 {
                return lattice.height(uv);
            }
            let [c0, ..] = cell.corners(stride);
            let s = stride as f64;
            let f = (uv - DVec2::new(c0.0 as f64, c0.1 as f64)) / s;
            on_triangles(f.clamp(DVec2::ZERO, DVec2::ONE), |di, dj| {
                let (u, v) = (c0.0 + di * stride, c0.1 + dj * stride);
                lattice.sample(u, v) + lifts.get(&(u, v)).copied().unwrap_or(0.0)
            })
        };

        // Each piece's vertices, into its tile's chunk.
        struct Building {
            vertices: Vec<Vertex>,
            seen: HashMap<Vec<u32>, u32>,
            paved: Vec<u32>,
            paint: Vec<u32>,
            origin: DVec3,
        }
        let mut chunks: HashMap<TileId, Building> = HashMap::new();
        // The lines each piece's distances are to, and whether it is
        // inside either pair; first for every piece, so that a corner of
        // the outline a piece drawn whole has is pushed by none.
        type Lines = [Option<(DVec2, DVec2, Option<(DVec2, DVec2)>)>; 2];
        let choices: Vec<(Lines, bool, bool)> = laps::parallel::map(&pieces, |_, piece| {
            let plan_of = to_plan;
            let centroid = piece.points.iter().map(|p| plan_of(p.uv)).sum::<DVec2>() / piece.points.len() as f64;
            // The lines its distances are to.
            let mut turned_in = false;
            let mut return_lines: Option<[Option<(DVec2, DVec2, Option<(DVec2, DVec2)>)>; 2]> = None;
            let lines: [Option<(DVec2, DVec2, Option<(DVec2, DVec2)>)>; 2] = match piece.of {
                Source::Mark(_) => [None, None],
                Source::Area => {
                    let mut candidates: Vec<usize> = Vec::new();
                    for p in &piece.points {
                        for on in [p.on, p.next] {
                            match on {
                                On::Corner(r, i) => candidates.extend([sides.before(r, i), sides.of(r, i)]),
                                On::Side(r, i) => candidates.push(sides.of(r, i)),
                                On::Inside => {}
                            }
                        }
                    }
                    candidates.sort_unstable();
                    candidates.dedup();
                    candidates.sort_by(|&a, &b| sides.distance(a, centroid).total_cmp(&sides.distance(b, centroid)));
                    // A piece that touches no outline is blurred by the
                    // nearest side only where that side's line has the
                    // whole piece inside it, and the side is nearest
                    // along its length, not at an end.
                    let plans: Vec<DVec2> = piece.points.iter().map(|p| plan_of(p.uv)).collect();
                    let clear = |n: usize| {
                        let side = &sides.sides[n];
                        let e = side.b - side.a;
                        let t = (centroid - side.a).dot(e) / e.length_squared().max(1e-18);
                        (0.0..=1.0).contains(&t) && plans.iter().all(|p| (*p - side.a).dot(side.inward) >= 0.0)
                    };
                    let first = candidates.first().copied().or_else(|| sides.nearest(centroid).filter(|&n| clear(n)));
                    let distance = |n: usize, p: DVec2| (p - sides.sides[n].a).dot(sides.sides[n].inward);
                    let cuts = |n: usize| plans.iter().any(|p| distance(n, *p) < -1e-6);
                    // A second side where it meets the first at a corner
                    // of the piece's, or, where the first's line runs
                    // through the piece, its neighbour there: the corner
                    // turns in, and the pavement is inside either.
                    let second = first.and_then(|f| {
                        let (before, after) = sides.around(f);
                        if cuts(f) {
                            [before, after].into_iter().min_by(|&x, &y| sides.distance(x, centroid).total_cmp(&sides.distance(y, centroid)))
                        } else {
                            candidates.iter().copied().find(|&c| (c == before || c == after) && c != f && sides.sides[c].inward.dot(sides.sides[f].inward).abs() < 0.9)
                        }
                    });
                    turned_in = match (first, second) {
                        (Some(f), Some(c)) => {
                            let (into, out) = if sides.around(f).1 == c { (f, c) } else { (c, f) };
                            let (a, b) = (&sides.sides[into], &sides.sides[out]);
                            (a.b - a.a).perp_dot(b.b - b.a) < 0.0
                        }
                        _ => false,
                    };
                    // Each with the side that faces it across the
                    // pavement where the piece is, unless that side's line
                    // runs through the piece: its own line, so that the
                    // strip between is exact however the two lie.
                    let lines = [first, second].map(|n| {
                        n.map(|n| {
                            let side = &sides.sides[n];
                            let e = side.b - side.a;
                            let foot = side.a + e * ((centroid - side.a).dot(e) / e.length_squared().max(1e-18)).clamp(0.0, 1.0);
                            let facing = sides.hit(foot, side.inward, n).map(|(_, f)| f).filter(|&f| !cuts(f));
                            (n, facing)
                        })
                    });
                    // What the shader makes of the middle where a pixel
                    // is a point: if it is not covered, the piece is
                    // drawn whole, unblurred.
                    let inside = |line: &Option<(usize, Option<usize>)>, p: DVec2| line.is_none_or(|(n, f)| distance(n, p) >= -0.01 && f.is_none_or(|f| distance(f, p) >= -0.01));
                    let covered = if turned_in { plans.iter().all(|&p| inside(&lines[0], p)) || plans.iter().all(|&p| inside(&lines[1], p)) } else { plans.iter().all(|&p| inside(&lines[0], p) && inside(&lines[1], p)) };
                    // Failing that, the nearest side it touches alone
                    // whose line has all of it inside: its other edges
                    // drawn as the pixels' samples fall.
                    let alone = || candidates.iter().copied().chain(first).find(|&n| !cuts(n)).map(|n| (sides.sides[n].a, sides.sides[n].inward, None));
                    if !covered {
                        turned_in = false;
                        let one = alone();
                        return_lines = Some([one, None]);
                    }
                    if let Some(lines) = return_lines {
                        lines
                    } else {
                        lines.map(|l| l.map(|(n, f)| (sides.sides[n].a, sides.sides[n].inward, f.map(|f| (sides.sides[f].a, sides.sides[f].inward)))))
                    }
                }
            };
            let whole = matches!(piece.of, Source::Area) && lines[0].is_none() && lines[1].is_none() && return_lines.is_some();
            (lines, turned_in, whole)
        });
        let frozen: std::collections::HashSet<(u64, u64)> = pieces
            .iter()
            .zip(&choices)
            .filter(|(_, (_, _, whole))| *whole)
            .flat_map(|(piece, _)| piece.points.iter().filter(|p| p.on != On::Inside).map(|p| (p.uv.x.to_bits(), p.uv.y.to_bits())))
            .collect();
        WHOLE.fetch_add(choices.iter().filter(|(_, _, whole)| *whole).count(), std::sync::atomic::Ordering::Relaxed);
        let made: Vec<Vec<Placed>> = laps::parallel::map(&pieces, |n, piece| {
            let [c0, ..] = piece.cell.corners(stride);
            let (tile, shift) = lattice.tile_of(c0);
            let normals = &normals[&tile];
            let local_of = |uv: DVec2| uv + shift;
            let plan_of = to_plan;
            let (lines, turned_in, _) = choices[n];
            piece
                .points
                .iter()
                .map(|p| {
                    let uv = p.uv;
                    let (lat, lon) = lattice.degrees(uv);
                    let h = height(uv, piece.cell);
                    let ecef = geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, h));
                    let at = plan_of(uv);
                    let local = local_of(uv);
                    // Where it is pushed, in the plan, and how far at most.
                    let (push, cap) = match (piece.of, p.on) {
                        (Source::Area, On::Corner(r, i)) => {
                            let (s1, s2) = (&sides.sides[sides.before(r, i)], &sides.sides[sides.of(r, i)]);
                            (mitre(-s1.inward, -s2.inward), s1.gap.min(s2.gap) / 2.0)
                        }
                        (Source::Area, On::Side(r, i)) => {
                            let s = &sides.sides[sides.of(r, i)];
                            (-s.inward, s.gap / 2.0)
                        }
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
                    };
                    let (push, cap) = if frozen.contains(&(uv.x.to_bits(), uv.y.to_bits())) && matches!(piece.of, Source::Area) { (DVec2::ZERO, 0.0) } else { (push, cap) };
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
                    }
                    .with_position(ecef)
                })
                .collect()
        });
        for (piece, vertices) in pieces.iter().zip(made) {
            let [c0, ..] = piece.cell.corners(stride);
            let (tile, _) = lattice.tile_of(c0);
            let chunk = chunks.entry(tile).or_insert_with(|| {
                let (lat, lon) = tile.sample_position(128, 128);
                Building { vertices: Vec::new(), seen: HashMap::new(), paved: Vec::new(), paint: Vec::new(), origin: geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, pavement.height)) }
            });
            let indices: Vec<u32> = vertices
                .into_iter()
                .map(|v| {
                    let v = Vertex { position: (v.positioned - chunk.origin).as_vec3().to_array(), ..v.vertex };
                    let key = { let mut b = Vec::new(); v.write(&mut b); b.chunks(4).map(|w| u32::from_le_bytes(w.try_into().unwrap())).collect::<Vec<u32>>() };
                    let next = chunk.vertices.len() as u32;
                    *chunk.seen.entry(key).or_insert_with(|| {
                        chunk.vertices.push(v);
                        next
                    })
                })
                .collect();
            let into = if matches!(piece.of, Source::Mark(_)) { &mut chunk.paint } else { &mut chunk.paved };
            for t in 1..indices.len() - 1 {
                let tri = [indices[0], indices[t], indices[t + 1]];
                if tri[0] != tri[1] && tri[1] != tri[2] && tri[0] != tri[2] {
                    into.extend(tri);
                }
            }
        }
        let mut tiles: Vec<TileId> = chunks.keys().copied().collect();
        tiles.sort();
        let chunks: Vec<Chunk> = tiles
            .into_iter()
            .map(|tile| {
                let b = chunks.remove(&tile).expect("listed");
                let radius = b.vertices.iter().map(|v| glam::Vec3::from_array(v.position).length() as f64).fold(0.0, f64::max);
                let paint = b.paved.len() as u32;
                let mut indices = b.paved;
                indices.extend(b.paint);
                Chunk { tile, origin: b.origin, radius, vertices: b.vertices, indices, paint }
            })
            .collect();
        laps::lap("paving: vertices");
        let whole = WHOLE.swap(0, std::sync::atomic::Ordering::Relaxed);
        if whole > 0 {
            eprintln!("pavement at {tolerance} m: {whole} of {} pieces drawn whole, their edges unblurred: the lines near them would leave some of them bare", pieces.len());
        }
        out.push(Paving { tolerance, error, chunks });
    }
    Ok(out)
}

/// A vertex being made: its attributes, and where it is in ECEF.
struct Placed {
    vertex: Vertex,
    positioned: DVec3,
}

impl Vertex {
    fn with_position(self, ecef: DVec3) -> Placed {
        Placed { vertex: self, positioned: ecef }
    }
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
) -> Result<Vec<Piece>, String> {
    let mut out = Vec::new();
    for (n, area) in drawn.areas.iter().enumerate() {
        out.extend(area_pieces(area, ring_of_area[n], stride, to_uv)?);
    }
    // Pieces the next level does not pave fade out before it is drawn.
    if let Some(next) = next {
        for piece in out.iter_mut() {
            let middle = piece.points.iter().map(|p| p.uv).sum::<DVec2>() / piece.points.len() as f64;
            if !next.paved(to_plan(middle)) {
                piece.fade = gone_at;
            }
        }
    }
    for (m, mark) in drawn.marks.iter().enumerate() {
        let corners: Vec<Point> = (0..4).map(|i| Point { uv: to_uv(DVec2::from_array(mark.corners[i])), on: On::Corner(0, i as u32), next: On::Side(0, i as u32) }).collect();
        let fade = match next {
            Some(next) if !next.marks.contains(mark) => gone_at,
            _ => 0.0,
        };
        for (cell, points) in cut(&corners, stride) {
            out.push(Piece { cell, points, of: Source::Mark(m), kind: mark.kind, fade });
        }
    }
    Ok(out)
}

/// An area cut along the lattice of `stride` cells: a triangle of the
/// lattice it covers whole as itself; one its outline crosses as the
/// area's rings clipped to it (Sutherland and Hodgman, "Reentrant
/// polygon clipping", Communications of the ACM 17(1), 1974), which
/// meet where they cross its sides to the last bit (`clip`),
/// triangulated.
fn area_pieces(area: &Area, first_ring: u32, stride: i64, to_uv: &(dyn Fn(DVec2) -> DVec2 + Sync)) -> Result<Vec<Piece>, String> {
    let s = stride as f64;
    let rings: Vec<Vec<Point>> = area
        .rings()
        .iter()
        .enumerate()
        .map(|(r, ring)| {
            let r = first_ring + r as u32;
            (0..ring.len()).map(|i| Point { uv: to_uv(DVec2::from_array(ring[i])), on: On::Corner(r, i as u32), next: On::Side(r, i as u32) }).collect()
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
                    let points = cell.corners(stride).map(|(u, v)| Point { uv: DVec2::new(u as f64, v as f64), on: On::Inside, next: On::Inside }).to_vec();
                    out.push(Piece { cell, points, of: Source::Area, kind: area.kind, fade: 0.0 });
                }
            }
        }
    }
    let clipped: Vec<Result<Vec<Vec<Point>>, f64>> = laps::parallel::map(&crossed, |_, cell| {
        let c = cell.corners(stride).map(|(u, v)| DVec2::new(u as f64, v as f64));
        let inside: Vec<Vec<Point>> = rings.iter().map(|ring| clip(&clip(&clip(ring, c[0], c[1]), c[1], c[2]), c[2], c[0])).collect();
        let area_of = |p: &[Point]| if p.len() >= 3 { polygon_area(p) } else { 0.0 };
        let wanted: f64 = inside.iter().map(|p| area_of(p)).sum();
        let whole = s * s / 2.0;
        if wanted <= 1e-12 * whole {
            return Ok(Vec::new());
        }
        if wanted >= whole * (1.0 - 1e-9) {
            return Ok(vec![c.iter().map(|uv| Point { uv: *uv, on: On::Inside, next: On::Inside }).collect()]);
        }
        let outline = &inside[0];
        let holes: Vec<&Vec<Point>> = inside[1..].iter().filter(|h| h.len() >= 3 && area_of(h) < -1e-12 * whole).collect();
        triangulated(outline, &holes).filter(|t| (t.iter().map(|p| polygon_area(p)).sum::<f64>() - wanted).abs() <= 1e-7 * whole).ok_or(wanted)
    });
    // Where the clipped rings touch themselves in a way earcut does not
    // take, the area's own triangles clipped to the cell instead: more
    // pieces, the same pavement.
    let mut failed: HashMap<Cell, f64> = HashMap::new();
    for (cell, made) in crossed.iter().zip(clipped) {
        match made {
            Ok(made) => {
                for points in made {
                    out.push(Piece { cell: *cell, points, of: Source::Area, kind: area.kind, fade: 0.0 });
                }
            }
            Err(wanted) => {
                failed.insert(*cell, wanted);
            }
        }
    }
    if !failed.is_empty() {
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
        let index_in_ring = |k: usize| k - (0..k).filter(|&j| points[j].0 != points[k].0).count();
        let mut got: HashMap<Cell, Vec<Vec<Point>>> = HashMap::new();
        for t in triangles.chunks_exact(3) {
            let follows = |a: usize, b: usize| points[a].0 == points[b].0 && (index_in_ring(a) + 1) % points[a].1 == index_in_ring(b);
            let side = |a: usize, b: usize| if follows(a, b) { all[a].next } else { On::Inside };
            let mut tri = vec![Point { next: side(t[0], t[1]), ..all[t[0]] }, Point { next: side(t[1], t[2]), ..all[t[1]] }, Point { next: side(t[2], t[0]), ..all[t[2]] }];
            if polygon_area(&tri) < 0.0 {
                tri = vec![Point { next: side(t[2], t[1]), ..all[t[2]] }, Point { next: side(t[1], t[0]), ..all[t[1]] }, Point { next: side(t[0], t[2]), ..all[t[0]] }];
            }
            let (tlo, thi) = tri.iter().fold((DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)), |(lo, hi), p| (lo.min(p.uv), hi.max(p.uv)));
            for cb in (tlo.y / s).floor() as i64..=(thi.y / s).floor() as i64 {
                for ca in (tlo.x / s).floor() as i64..=(thi.x / s).floor() as i64 {
                    for upper in [false, true] {
                        let cell = Cell { a: ca, b: cb, upper };
                        if !failed.contains_key(&cell) {
                            continue;
                        }
                        let c = cell.corners(stride).map(|(u, v)| DVec2::new(u as f64, v as f64));
                        let piece = clip(&clip(&clip(&tri, c[0], c[1]), c[1], c[2]), c[2], c[0]);
                        if piece.len() >= 3 && polygon_area(&piece) > 1e-12 * s * s {
                            got.entry(cell).or_default().push(piece);
                        }
                    }
                }
            }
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
                out.push(Piece { cell, points, of: Source::Area, kind: area.kind, fade: 0.0 });
            }
        }
        eprintln!("{} triangles of the lattice cut from the area's triangles", failed.len());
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

/// How far to lift each corner of a lattice of `stride` cells for no
/// triangle with pieces in it to be below the finest ground, and how far
/// above it any is then at most.
fn lift(lattice: &Lattice, pieces: &[Piece], stride: i64) -> (HashMap<(i64, i64), f64>, f64) {
    let mut cells: Vec<Cell> = pieces.iter().map(|p| p.cell).collect();
    cells.sort_by_key(|c| (c.a, c.b, c.upper));
    cells.dedup();
    let s = stride as f64;
    let mut in_cell: HashMap<Cell, Vec<&Piece>> = HashMap::new();
    for piece in pieces {
        in_cell.entry(piece.cell).or_default().push(piece);
    }
    // For each cell: the finest ground less the plane through its
    // corners, wherever there is pavement in it: at every sample within
    // a piece, and at each piece's corners.
    let below: Vec<(f64, f64)> = laps::parallel::map(&cells, |_, cell| {
        let [c0, ..] = cell.corners(stride);
        let corner = |di: i64, dj: i64| lattice.sample(c0.0 + di * stride, c0.1 + dj * stride);
        let origin = DVec2::new(c0.0 as f64, c0.1 as f64);
        let plane = |uv: DVec2| on_triangles(((uv - origin) / s).clamp(DVec2::ZERO, DVec2::ONE), corner);
        let mine = &in_cell[cell];
        let covers = |p: DVec2| {
            mine.iter().any(|piece| (0..piece.points.len()).all(|n| (piece.points[(n + 1) % piece.points.len()].uv - piece.points[n].uv).perp_dot(p - piece.points[n].uv) >= -1e-9))
        };
        let (mut most, mut least) = (0.0f64, f64::MAX);
        let mut at = |uv: DVec2, ground: f64| {
            let d = ground - plane(uv);
            most = most.max(d);
            least = least.min(d);
        };
        for dj in 0..=stride {
            for di in 0..=stride {
                let uv = origin + DVec2::new(di as f64, dj as f64);
                if covers(uv) {
                    at(uv, lattice.sample(c0.0 + di, c0.1 + dj));
                }
            }
        }
        for piece in mine {
            for p in &piece.points {
                at(p.uv, lattice.height(p.uv));
            }
        }
        (most, least.min(0.0))
    });
    let mut lifts: HashMap<(i64, i64), f64> = HashMap::new();
    for (cell, (most, _)) in cells.iter().zip(&below) {
        for (u, v) in cell.corners(stride) {
            let l = lifts.entry((u, v)).or_insert(0.0);
            *l = l.max(*most);
        }
    }
    // Above the ground, once lifted: the most a corner is lifted less
    // the least the ground is below the plane.
    let error = cells
        .iter()
        .zip(&below)
        .map(|(cell, (_, least))| cell.corners(stride).iter().map(|c| lifts[c]).fold(0.0, f64::max) - least.min(0.0))
        .fold(0.0, f64::max);
    (lifts, error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_are_ieee_halves() {
        for v in [0.0f32, 1.0, -2.5, 0.152, 4096.0, 65504.0, 6.0e-5, 1.0e-7, 0.333_333] {
            let back = f16_value(f16_bits(v));
            assert!((back - v).abs() <= v.abs() / 1024.0 + 6.0e-8, "{v} came back as {back}");
        }
        assert_eq!(f16_bits(1.0), 0x3c00);
        assert_eq!(f16_bits(-2.0), 0xc000);
        assert_eq!(f16_value(0x7bff), 65504.0);
    }

    fn square(lo: f64, hi: f64) -> Vec<Point> {
        [[lo, lo], [hi, lo], [hi, hi], [lo, hi]]
            .iter()
            .enumerate()
            .map(|(i, p)| Point { uv: DVec2::from_array(*p), on: On::Corner(0, i as u32), next: On::Side(0, i as u32) })
            .collect()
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
            Point { uv: DVec2::new(0.1, 0.05), on: On::Corner(0, 0), next: On::Side(0, 0) },
            Point { uv: DVec2::new(0.9, 0.05), on: On::Corner(0, 1), next: On::Side(0, 1) },
            Point { uv: DVec2::new(0.9, 0.5), on: On::Corner(0, 2), next: On::Side(0, 2) },
            Point { uv: DVec2::new(0.6, 0.5), on: On::Corner(0, 3), next: On::Side(0, 3) },
            Point { uv: DVec2::new(0.6, 0.2), on: On::Corner(0, 4), next: On::Side(0, 4) },
        ];
        let lower = Cell { a: 0, b: 0, upper: false }.corners(1).map(|(u, v)| DVec2::new(u as f64, v as f64));
        let clipped = clip(&clip(&clip(&ring, lower[0], lower[1]), lower[1], lower[2]), lower[2], lower[0]);
        let triangles = triangulated(&clipped, &[]).expect("it triangulates");
        let area: f64 = triangles.iter().map(|t| polygon_area(t)).sum();
        assert!((area - polygon_area(&clipped)).abs() < 1e-12);
        assert!(triangles.iter().all(|t| polygon_area(t) >= 0.0));
    }

    #[test]
    fn a_level_comes_back_from_its_file_as_written() {
        let vertex = Vertex {
            position: [1.5, -2.25, 0.125],
            grid: [12.5, 200.25],
            normal: [0.0, 0.0, 1.0],
            push: [0.5, -0.5, 0.0],
            slopes: [-1.0, 0.0, 1.0, 0.0],
            edges: [0.0, 4096.0, 0.152, 4096.0],
            kind: kind::YELLOW,
            fade: 1.6,
            cap: 4096.0,
            union: true,
        };
        let paving = Paving {
            tolerance: 0.5,
            error: 0.0,
            chunks: vec![Chunk {
                tile: TileId { level: 13, x: 2634, y: 5800 },
                origin: DVec3::new(-2694804.25, -4293378.5, 3858140.125),
                radius: 1234.5,
                vertices: vec![vertex.rounded(); 3],
                indices: vec![0, 1, 2],
                paint: 0,
            }],
        };
        let back = Paving::decode(&paving.encode()).unwrap();
        assert_eq!(back, paving);
        assert_eq!(back.chunks[0].vertices[0].kind, kind::YELLOW);
        assert!(Paving::decode(b"LMK1....").is_err());
    }
}
