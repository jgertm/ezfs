//! A tile of roads as the terrain's shader reads it: one table of
//! 32-bit words (`render/shaders/roads.wgsl` is the reader, and
//! `sample`, `area_at` and `mark_at` here its twins for tests).
//!
//! # Coordinates
//!
//! The shader knows where a fragment is in the tile as two numbers from
//! 0 to 256, east and north: the terrain grid's own coordinates, a unit
//! being the distance between two of a tile's samples. Everything in
//! the table is in the same units. A unit is `spacing` metres north to
//! south.
//!
//! # Cells
//!
//! What a pixel needs is what comes within its footprint, and a pixel's
//! footprint may be a few centimetres or a kilometre long. So the table
//! is a quadtree of cells: at depth `d` a cell is `cell(d)` units on a
//! side, and lists every road, side of an area and mark of paint that
//! comes within `margin(d)` units of it, east or north. A fragment whose
//! footprint reaches `h` units from its middle, east and north, reads
//! the deepest cell holding it whose margin is at least `h`, and finds
//! there everything that covers any of it. The cells of depths 0 to
//! `DENSE` are all there; below that a cell is divided only where it
//! lists more than `CROWDED` things (roads count only down to
//! `ROADS_DEEPEST`), or where a finer depth has what it has not (an
//! outline less straightened, a mark too small for it), down to
//! `DEEPEST`.
//!
//! | depth | cell, units | margin, units | at level 13, m |
//! |-------|-------------|---------------|----------------|
//! | 0     | 256         | 64            | 2,450 and 610  |
//! | 1-4   | halving     | halving       |                |
//! | 5     | 8           | 2             | 77 and 19      |
//! | 6, 7  | 4, 2        | 2             |                |
//! | 8-12  | halving     | as the cell   | 0.6 at 12      |
//!
//! Roads are listed from depth 5, with the margin of 2 units they have
//! always had; a pixel larger than that reads them from the far field.
//! Areas and marks are listed at every depth: a pixel that grazes the
//! ground along a runway is long, and the runway's edges stay sharp
//! across it however long it is.
//!
//! # Areas
//!
//! An area is drawn as its outline, not as triangles: a cell lists the
//! sides of the outlines that come within its margin, and holds which
//! area, if any, is at a point of its own, its reference. A fragment
//! counts the sides that cross the line from the reference to itself,
//! and each one crossed takes it into or out of that side's area:
//! Nehab and Hoppe, "Random-access rendering of general vector
//! graphics", ACM Transactions on Graphics 27(5), 2008. A cell inside
//! an apron lists nothing of it and costs nothing. Areas do not
//! overlap, so where a fragment is is the exclusive or of the areas'
//! numbers it crossed into and out of, and of the reference's.
//!
//! The reference is one of `REFERENCES`, a point of the cell placed
//! where no lattice point is, the first that is not within `CLEAR`
//! units of a side the cell lists; the table says which. A side is the
//! version of the area's outline that serves the cell's depth
//! (`RoadTile`'s `Version`), straightened to `tolerance` of it.
//!
//! # The table
//!
//! | words          | content                                              |
//! |----------------|------------------------------------------------------|
//! | 0              | 1, or 0 for a tile with nothing in it                |
//! | 1              | where the cells begin                                |
//! | 2              | where the references begin                           |
//! | 3              | where the segments of roads begin                    |
//! | 4              | where the far field begins                           |
//! | 5              | the number of segments                               |
//! | 6              | where the sides of areas begin                       |
//! | 7              | where the marks begin                                |
//! | 8              | where the areas begin                                |
//! | 9              | the number of cells                                  |
//! | 10             | where the land's light begins; 0 for none            |
//! | 11             | zero; the page sets it to 1 where it draws buildings, whose own light is then theirs near the camera (README, "Buildings") |
//! | 12-15          | zero                                                 |
//! | 4 each         | cells: depths 0 to `DENSE` in full, each by rows from the south; then the divided cells' quarters, four together, south-west, south-east, north-west, north-east |
//! | ...            | references: for each cell its segments', then its sides', then its marks' indices |
//! | 8 each         | segments                                             |
//! | 5 each         | sides                                                |
//! | 9 each         | marks                                                |
//! | 1 each         | areas                                                |
//! | 3 each         | the far field: `FAR` by `FAR` cells, then half as many a side, down to one |
//! | 1 each         | the land's light: `tile::GLOW` by `tile::GLOW` cells, then half as many a side, down to one: the street lights' illuminance in the low byte, the other light's exitance in the next, and the buildings' share of that in the third, as `tile::glow_byte` |
//!
//! A cell:
//!
//! | word | content                                                      |
//! |------|--------------------------------------------------------------|
//! | 0    | where its references begin, counted from the first          |
//! | 1    | bits 0-9 how many segments, 10-20 how many sides, 21-31 how many marks |
//! | 2    | where its quarters begin, or 0 if it is not divided          |
//! | 3    | bits 0-23 the area at its reference, 0 for none, else the area's index plus one; 24-25 which reference |
//!
//! A segment:
//!
//! | word | content                                                      |
//! |------|--------------------------------------------------------------|
//! | 0, 1 | its beginning, east and north, as f32                        |
//! | 2, 3 | its end                                                      |
//! | 4    | half its paved width, m, f32                                 |
//! | 5    | the distance along its way at its beginning, m, f32          |
//! | 6    | bits 0-3 surface, 4-7 lanes, 8 one way, 9-11 style, 12-15 how many levels above the tile's its `min_level` is, 16-19 its class's rank, 20-25 and 26-31 its shoulders left and right in units of 0.2 m |
//! | 7    | its chain, and in bit 31 whether it is lit (`lighting`)     |
//!
//! A side is its beginning and end as four f32, then its area's number;
//! the area is on its left. A mark is its four corners, anticlockwise,
//! as eight f32, then bits 0-3 its colour (`Paint`) and 4-7 how many
//! levels above the tile's its `min_level` is. An area is bits 0-3 its
//! surface and 4-7 how many levels above the tile's its `min_level` is.
//!
//! # The far field
//!
//! Towards the horizon a pixel is much longer on the ground than it is
//! wide, and spans more road than any list of segments should be
//! walked for. There the shader stops asking which segments cover the
//! pixel and asks how much of the ground is road: the share of each
//! cell of a grid `FAR` to a side that is paved, and the same for the
//! cells of every coarser grid down to one cell for the tile, between
//! which it reads as a texture's levels are read. A cell is two words,
//! eight shares of 0 to 255: for each of four groups of fading
//! (`min_level` 0, 1, 2 and 3 or more levels above the tile's), the
//! share that is dark pavement (asphalt) in the first word and the
//! share that is light (concrete, gravel, ballast) in the second; in
//! the third, the mean illuminance the cell's lit roads' heads shed on
//! it, as `tile::glow_byte` encodes it. Areas are not in it: they are
//! listed for pixels of any size.

use crate::class::Surface;
use crate::lighting::lighting;
use crate::tile::{FINE, GLOW, RoadTile, UNITS, glow_byte, glow_value, in_quad};

/// Units of the shader's coordinates along a tile's side: the terrain
/// grid's cells.
pub const SIDE: f32 = 256.0;

/// How far beyond its own edges a cell lists segments of roads, in
/// samples: a pixel up to twice this across finds all its roads.
pub const REACH: f32 = 2.0;

/// Cells along a side of the far field's finest grid.
pub const FAR: usize = 64;

/// Words to a segment, a side, a mark and a cell.
pub const SEGMENT_WORDS: usize = 8;
pub const SIDE_WORDS: usize = 5;
pub const MARK_WORDS: usize = 9;
pub const CELL_WORDS: usize = 4;

const HEADER: usize = 16;

/// The deepest depth whose cells are all there, and the deepest.
pub const DENSE: usize = 5;
pub const DEEPEST: usize = 12;

/// The deepest depth that roads alone divide a cell down to: cells of
/// two samples, which a pixel that sees roads is no smaller than a
/// quarter of. Below it a road's segments are few in any cell, and the
/// tables of a city would grow without end.
pub const ROADS_DEEPEST: usize = 7;

/// How many things a cell may list before it is divided, and the most
/// of each kind it can list.
const CROWDED: usize = 24;
const MOST: [usize; 3] = [1023, 2047, 2047];

/// Where a cell's reference may be, as shares of its side east and
/// north: none is a multiple of a power of two, as lattice points are.
pub const REFERENCES: [[f32; 2]; 4] = [[0.5123, 0.5071], [0.3137, 0.6713], [0.7071, 0.2929], [0.2071, 0.8142]];

/// How far from every side a cell lists its reference must be, units:
/// a centimetre at level 13, a hundred times what 32-bit arithmetic
/// can put a point on the wrong side of a side by.
pub const CLEAR: f32 = 1e-3;

/// The side of a cell at a depth, units.
pub fn cell(depth: usize) -> f32 {
    SIDE / (1u32 << depth) as f32
}

/// How far beyond its edges a cell at a depth lists things, units.
pub fn margin(depth: usize) -> f32 {
    if depth <= DENSE { 64.0 / (1u32 << depth) as f32 } else { cell(depth).min(REACH) }
}

/// How far the outline of an area may be straightened for the cells of
/// a depth in a tile of a level, m: a 32nd of the cell's margin, which
/// is half the footprint of the largest pixel it serves, and never less
/// than 5 cm.
pub fn tolerance(level: u8, depth: usize) -> f64 {
    (margin(depth) as f64 * crate::tile::spacing(level) / 32.0).max(0.05)
}

/// The index of the first cell of a depth no deeper than `DENSE`.
pub fn first_cell(depth: usize) -> usize {
    ((1usize << (2 * depth)) - 1) / 3
}

/// The table for a tile with nothing in it: what the shader reads
/// where there is no tile.
pub fn empty() -> Vec<u32> {
    vec![0; HEADER]
}

/// The most a tile's table may be, bytes: what the page gives the
/// shader in one buffer.
pub const MOST_BYTES: usize = 2 << 20;

/// A tile's table.
pub struct Table {
    pub words: Vec<u32>,
    /// Things left out of a cell's list because it was full. None in
    /// any tile built so far.
    pub dropped: usize,
    /// Cells with no reference clear of their sides: none so far.
    pub unclear: usize,
}

struct Segment {
    a: [f32; 2],
    b: [f32; 2],
    half_width: f32,
    start: f32,
    attributes: u32,
    chain: u32,
    /// Fading group, and whether its surface is a light one.
    group: usize,
    light: bool,
    /// The lumens its heads shed on the ground for each metre of it, if
    /// it is lit.
    lumens_per_metre: f32,
}

/// A side of an area's outline in one version.
struct Edge {
    a: [f32; 2],
    b: [f32; 2],
    /// The area's index plus one.
    area: u32,
    /// Which of the area's versions.
    version: usize,
}

struct Mark {
    corners: [[f32; 2]; 4],
    attributes: u32,
    coarsest: usize,
}

/// Metres to a unit of the shader's coordinates at the tile's middle:
/// east, north.
pub fn metres(tile: &RoadTile) -> [f32; 2] {
    let lat = tile.id.south() + tile.id.size() / 2.0;
    tile.metres(lat).map(|m| (m * UNITS as f64 / SIDE as f64) as f32)
}

fn above(tile: &RoadTile, min_level: u8) -> u32 {
    tile.id.level.saturating_sub(min_level).min(15) as u32
}

fn segments(tile: &RoadTile) -> Vec<Segment> {
    let scale = SIDE / UNITS as f32;
    let metres = metres(tile);
    let mut out = Vec::new();
    for line in &tile.lines {
        let above = above(tile, line.min_level);
        let shoulder = |m: f32| ((m * 5.0).round() as u32).min(63);
        let attributes = line.surface as u32
            | (line.lanes.min(15) as u32) << 4
            | (line.one_way as u32) << 8
            | (line.style as u32 & 7) << 9
            | above << 12
            | (line.class.rank() & 15) << 16
            | shoulder(line.shoulders[0]) << 20
            | shoulder(line.shoulders[1]) << 26;
        let mut start = line.start;
        for pair in line.points.windows(2) {
            let a = [pair[0][0] as f32 * scale, pair[0][1] as f32 * scale];
            let b = [pair[1][0] as f32 * scale, pair[1][1] as f32 * scale];
            let length = ((b[0] - a[0]) * metres[0]).hypot((b[1] - a[1]) * metres[1]);
            let lighting = line.lit.then(|| lighting(line.class, tile.jurisdiction)).flatten();
            if length > 0.0 {
                assert!(line.chain < 1 << 31, "a chain number is under 2^31");
                out.push(Segment {
                    a,
                    b,
                    half_width: line.width / 2.0,
                    start,
                    attributes,
                    chain: line.chain | (lighting.is_some() as u32) << 31,
                    group: (above as usize).min(3),
                    light: line.surface != Surface::Asphalt,
                    lumens_per_metre: lighting.map_or(0.0, |l| l.lumens_per_metre()),
                });
            }
            start += length;
        }
    }
    out
}

/// A point of the fine lattice in the shader's units.
fn fine(p: [i32; 2]) -> [f32; 2] {
    let scale = SIDE as f64 / (UNITS as f64 * FINE as f64);
    [(p[0] as f64 * scale) as f32, (p[1] as f64 * scale) as f32]
}

fn edges(tile: &RoadTile) -> Vec<Edge> {
    let mut out = Vec::new();
    for (n, area) in tile.areas.iter().enumerate() {
        for (version, rings) in area.versions.iter().enumerate() {
            for ring in &rings.rings {
                for k in 0..ring.len() {
                    let (a, b) = (fine(ring[k]), fine(ring[(k + 1) % ring.len()]));
                    if a != b {
                        out.push(Edge { a, b, area: n as u32 + 1, version });
                    }
                }
            }
        }
    }
    out
}

fn marks(tile: &RoadTile) -> Vec<Mark> {
    tile.marks
        .iter()
        .map(|mark| Mark { corners: mark.corners.map(fine), attributes: mark.paint as u32 | above(tile, mark.min_level) << 4, coarsest: mark.coarsest as usize })
        .collect()
}

/// Whether the segment from `a` to `b` meets the box from `lo` to
/// `hi`: Liang and Barsky's clipping, "A new concept and method for
/// line clipping", ACM Transactions on Graphics 3(1), 1984.
fn meets(a: [f32; 2], b: [f32; 2], lo: [f32; 2], hi: [f32; 2]) -> bool {
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for axis in 0..2 {
        let d = b[axis] - a[axis];
        for (p, q) in [(-d, a[axis] - lo[axis]), (d, hi[axis] - a[axis])] {
            if p == 0.0 {
                if q < 0.0 {
                    return false;
                }
            } else {
                let t = q / p;
                if p < 0.0 {
                    t0 = t0.max(t);
                } else {
                    t1 = t1.min(t);
                }
            }
        }
    }
    t0 <= t1
}

/// Whether a convex quadrilateral meets a box: by the separating axes
/// of both.
fn quad_meets(corners: &[[f32; 2]; 4], lo: [f32; 2], hi: [f32; 2]) -> bool {
    for axis in 0..2 {
        if corners.iter().all(|c| c[axis] < lo[axis]) || corners.iter().all(|c| c[axis] > hi[axis]) {
            return false;
        }
    }
    let square = [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
    (0..4).all(|n| {
        let (a, b) = (corners[n], corners[(n + 1) % 4]);
        a == b || !square.iter().all(|s| (b[0] - a[0]) * (s[1] - a[1]) - (b[1] - a[1]) * (s[0] - a[0]) < 0.0)
    })
}

/// The distance from a point to a segment.
fn distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (d, e) = ([p[0] - a[0], p[1] - a[1]], [b[0] - a[0], b[1] - a[1]]);
    let along = ((d[0] * e[0] + d[1] * e[1]) / (e[0] * e[0] + e[1] * e[1]).max(1e-12)).clamp(0.0, 1.0);
    (d[0] - e[0] * along).hypot(d[1] - e[1] * along)
}

/// Things sorted into squares of the plane, for finding what comes
/// near a box quickly. The squares cover the tile and its widest
/// margin; what lies beyond is in the squares at the border.
struct Buckets {
    lists: Vec<Vec<u32>>,
}

const BUCKETS: usize = 64;
const BUCKETS_FROM: f32 = -64.0;
const BUCKET: f32 = (SIDE + 128.0) / BUCKETS as f32;

fn bucket(v: f32) -> usize {
    ((v - BUCKETS_FROM) / BUCKET).floor().clamp(0.0, BUCKETS as f32 - 1.0) as usize
}

impl Buckets {
    fn new(boxes: impl Iterator<Item = ([f32; 2], [f32; 2])>) -> Buckets {
        let mut lists = vec![Vec::new(); BUCKETS * BUCKETS];
        for (n, (lo, hi)) in boxes.enumerate() {
            for row in bucket(lo[1])..=bucket(hi[1]) {
                for column in bucket(lo[0])..=bucket(hi[0]) {
                    lists[row * BUCKETS + column].push(n as u32);
                }
            }
        }
        Buckets { lists }
    }

    /// Everything in the squares the box touches, each once, ascending.
    fn near(&self, lo: [f32; 2], hi: [f32; 2], seen: &mut Vec<u32>, stamp: u32) -> Vec<u32> {
        let mut out = Vec::new();
        for row in bucket(lo[1])..=bucket(hi[1]) {
            for column in bucket(lo[0])..=bucket(hi[0]) {
                for &n in &self.lists[row * BUCKETS + column] {
                    if seen[n as usize] != stamp {
                        seen[n as usize] = stamp;
                        out.push(n);
                    }
                }
            }
        }
        out.sort_unstable();
        out
    }

    /// Everything in the squares from `from` eastwards in the row of `y`.
    fn east_of(&self, from: f32, y: f32, seen: &mut Vec<u32>, stamp: u32) -> Vec<u32> {
        self.near([from, y], [f32::MAX, y], seen, stamp)
    }
}

struct Builder<'a> {
    segments: &'a [Segment],
    edges: &'a [Edge],
    marks: &'a [Mark],
    /// For each depth, the version of each area that serves it.
    versions: Vec<Vec<Option<usize>>>,
    metres: [f32; 2],
    roads: Buckets,
    sides: Buckets,
    paint: Buckets,
    seen: [Vec<u32>; 3],
    stamp: u32,
    dropped: usize,
    unclear: usize,
}

/// A cell as it is built.
#[derive(Clone, Default)]
struct Cell {
    lists: [Vec<u32>; 3],
    quarters: u32,
    reference: u32,
    /// Whether a finer depth has something here this one has not: a
    /// side of an outline less straightened, a mark too small for this
    /// one. Then the cell is divided, crowded or not, so that a pixel
    /// small enough for that depth finds it.
    finer: bool,
}

impl Builder<'_> {
    fn cell(&mut self, depth: usize, lo: [f32; 2]) -> Cell {
        let (side, m) = (cell(depth), margin(depth));
        let (low, high) = ([lo[0] - m, lo[1] - m], [lo[0] + side + m, lo[1] + side + m]);
        self.stamp += 1;
        let stamp = self.stamp;
        let mut out = Cell::default();
        if depth >= DENSE {
            let widest = self.segments.iter().map(|s| s.half_width).fold(0.0, f32::max);
            let grow = [widest / self.metres[0] * 1.02, widest / self.metres[1]];
            for n in self.roads.near([low[0] - grow[0], low[1] - grow[1]], [high[0] + grow[0], high[1] + grow[1]], &mut self.seen[0], stamp) {
                let s = &self.segments[n as usize];
                let g = [s.half_width / self.metres[0] * 1.02, s.half_width / self.metres[1]];
                if meets(s.a, s.b, [low[0] - g[0], low[1] - g[1]], [high[0] + g[0], high[1] + g[1]]) {
                    out.lists[0].push(n);
                }
            }
        }
        let versions = &self.versions[depth];
        for n in self.sides.near(low, high, &mut self.seen[1], stamp) {
            let e = &self.edges[n as usize];
            let area = e.area as usize - 1;
            let mine = versions[area] == Some(e.version);
            // Versions are finest first: one before this depth's serves
            // a deeper depth.
            let theirs = depth < DEEPEST && versions[area].is_none_or(|v| e.version < v);
            if (mine || theirs) && meets(e.a, e.b, low, high) {
                if mine {
                    out.lists[1].push(n);
                }
                out.finer |= theirs;
            }
        }
        for n in self.paint.near(low, high, &mut self.seen[2], stamp) {
            let mark = &self.marks[n as usize];
            if quad_meets(&mark.corners, low, high) {
                if mark.coarsest <= depth {
                    out.lists[2].push(n);
                } else {
                    out.finer = true;
                }
            }
        }
        // The reference: the first place clear of every side listed.
        let place = |k: usize| [lo[0] + side * REFERENCES[k][0], lo[1] + side * REFERENCES[k][1]];
        let edges = self.edges;
        let clear = |p: [f32; 2]| out.lists[1].iter().all(|&n| distance(p, edges[n as usize].a, edges[n as usize].b) > CLEAR);
        let found = (0..REFERENCES.len()).find(|&k| clear(place(k)));
        self.unclear += found.is_none() as usize;
        let which = found.unwrap_or(0);
        let p = place(which);
        // Which area holds it, by the parity of the sides of each that a
        // ray from it eastwards crosses.
        self.stamp += 1;
        let mut parity = vec![false; versions.len()];
        for n in self.sides.east_of(p[0], p[1], &mut self.seen[1], self.stamp) {
            let e = &self.edges[n as usize];
            if versions[e.area as usize - 1] != Some(e.version) {
                continue;
            }
            if (e.a[1] > p[1]) != (e.b[1] > p[1]) {
                let x = e.a[0] as f64 + (p[1] - e.a[1]) as f64 / (e.b[1] - e.a[1]) as f64 * (e.b[0] - e.a[0]) as f64;
                if x > p[0] as f64 {
                    parity[e.area as usize - 1] ^= true;
                }
            }
        }
        let area = parity.iter().position(|&odd| odd).map_or(0, |n| n as u32 + 1);
        out.reference = area | (which as u32) << 24;
        for (kind, list) in out.lists.iter_mut().enumerate() {
            if list.len() > MOST[kind] {
                if kind == 0 {
                    // The widest stay.
                    list.sort_by(|a, b| self.segments[*b as usize].half_width.total_cmp(&self.segments[*a as usize].half_width));
                    list.truncate(MOST[0]);
                    list.sort_unstable();
                }
                self.dropped += list.len() - MOST[kind];
                list.truncate(MOST[kind]);
            }
        }
        out
    }
}

/// The land's light: each level's cells, one word each.
fn glow_levels(glow: &[[u8; 3]]) -> Vec<u32> {
    let mut level: Vec<[f32; 3]> = glow.iter().map(|b| [glow_value(b[0], 0), glow_value(b[1], 1), glow_value(b[2], 2)]).collect();
    let mut side = GLOW;
    let mut words = Vec::new();
    loop {
        words.extend(level.iter().map(|v| glow_byte(v[0], 0) as u32 | (glow_byte(v[1], 1) as u32) << 8 | (glow_byte(v[2], 2) as u32) << 16));
        if side == 1 {
            return words;
        }
        let half = side / 2;
        level = (0..half * half)
            .map(|n| {
                let (row, column) = (n / half, n % half);
                let mut mean = [0f32; 3];
                for (dr, dc) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    let child = level[(2 * row + dr) * side + 2 * column + dc];
                    for k in 0..3 {
                        mean[k] += child[k] / 4.0;
                    }
                }
                mean
            })
            .collect();
        side = half;
    }
}

/// Where the land's light begins in the table's header.
pub const GLOW_WORD: usize = 10;

/// The word of the header the page sets where it draws buildings.
pub const BUILDINGS_WORD: usize = 11;

/// Builds a tile's table: its roads, areas and marks, and the land's
/// light after them.
pub fn build(tile: &RoadTile) -> Table {
    let mut table = paved(tile);
    if let Some(glow) = &tile.glow {
        table.words[GLOW_WORD] = table.words.len() as u32;
        table.words.extend(glow_levels(glow));
    }
    table
}

/// The table of a tile's roads, areas and marks.
fn paved(tile: &RoadTile) -> Table {
    let metres = metres(tile);
    let segments = segments(tile);
    let edges = edges(tile);
    let marks = marks(tile);
    if segments.is_empty() && edges.is_empty() && marks.is_empty() {
        return Table { words: empty(), dropped: 0, unclear: 0 };
    }
    let bounds = |points: &[[f32; 2]]| {
        let lo = points.iter().fold([f32::MAX; 2], |lo, p| [lo[0].min(p[0]), lo[1].min(p[1])]);
        let hi = points.iter().fold([f32::MIN; 2], |hi, p| [hi[0].max(p[0]), hi[1].max(p[1])]);
        (lo, hi)
    };
    let mut builder = Builder {
        segments: &segments,
        edges: &edges,
        marks: &marks,
        versions: (0..=DEEPEST)
            .map(|depth| {
                tile.areas
                    .iter()
                    .map(|area| area.versions.iter().position(|version| version.coarsest as usize <= depth))
                    .collect()
            })
            .collect(),
        metres,
        roads: Buckets::new(segments.iter().map(|s| bounds(&[s.a, s.b]))),
        sides: Buckets::new(edges.iter().map(|e| bounds(&[e.a, e.b]))),
        paint: Buckets::new(marks.iter().map(|m| bounds(&m.corners))),
        seen: [vec![0; segments.len()], vec![0; edges.len()], vec![0; marks.len()]],
        stamp: 0,
        dropped: 0,
        unclear: 0,
    };
    // Every cell of the dense depths, then the quarters of those that
    // are crowded, four together, as they are made.
    let mut cells: Vec<Cell> = Vec::new();
    let mut places: Vec<(usize, [f32; 2])> = Vec::new();
    for depth in 0..=DENSE {
        let side = cell(depth);
        for row in 0..1usize << depth {
            for column in 0..1usize << depth {
                let lo = [column as f32 * side, row as f32 * side];
                cells.push(builder.cell(depth, lo));
                places.push((depth, lo));
            }
        }
    }
    let mut next = first_cell(DENSE);
    while next < cells.len() {
        let (depth, lo) = places[next];
        // Roads crowd a cell down to the finest grid roads had,
        // `ROADS_DEEPEST`; sides and marks to the deepest.
        let lists = &cells[next].lists;
        let crowded = if depth < ROADS_DEEPEST { lists.iter().map(Vec::len).sum::<usize>() } else { lists[1].len() + lists[2].len() } > CROWDED;
        if depth >= DENSE && depth < DEEPEST && (crowded || cells[next].finer) {
            cells[next].quarters = cells.len() as u32;
            let half = cell(depth + 1);
            for [dx, dy] in [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]] {
                let at = [lo[0] + dx * half, lo[1] + dy * half];
                cells.push(builder.cell(depth + 1, at));
                places.push((depth + 1, at));
            }
        }
        next += 1;
    }

    let mut references: Vec<u32> = Vec::new();
    let mut cell_words = Vec::with_capacity(cells.len() * CELL_WORDS);
    for cell in &cells {
        let [roads, sides, paint] = cell.lists.each_ref().map(|list| list.len() as u32);
        cell_words.extend([references.len() as u32, roads | sides << 10 | paint << 21, cell.quarters, cell.reference]);
        references.extend(cell.lists.iter().flatten());
    }
    let cells_at = HEADER;
    let references_at = cells_at + cell_words.len();
    let segments_at = references_at + references.len();
    let sides_at = segments_at + segments.len() * SEGMENT_WORDS;
    let marks_at = sides_at + edges.len() * SIDE_WORDS;
    let areas_at = marks_at + marks.len() * MARK_WORDS;
    let far_at = areas_at + tile.areas.len();
    let mut words = empty();
    words[..10].copy_from_slice(&[
        1,
        cells_at as u32,
        references_at as u32,
        segments_at as u32,
        far_at as u32,
        segments.len() as u32,
        sides_at as u32,
        marks_at as u32,
        areas_at as u32,
        cells.len() as u32,
    ]);
    words.extend(cell_words);
    words.extend(references);
    for segment in &segments {
        words.extend([
            segment.a[0].to_bits(),
            segment.a[1].to_bits(),
            segment.b[0].to_bits(),
            segment.b[1].to_bits(),
            segment.half_width.to_bits(),
            segment.start.to_bits(),
            segment.attributes,
            segment.chain,
        ]);
    }
    for edge in &edges {
        words.extend([edge.a[0].to_bits(), edge.a[1].to_bits(), edge.b[0].to_bits(), edge.b[1].to_bits(), edge.area]);
    }
    for mark in &marks {
        words.extend(mark.corners.iter().flat_map(|c| [c[0].to_bits(), c[1].to_bits()]));
        words.push(mark.attributes);
    }
    words.extend(tile.areas.iter().map(|area| area.surface as u32 | above(tile, area.min_level) << 4));
    words.extend(far_field(&segments, metres));
    Table { words, dropped: builder.dropped, unclear: builder.unclear }
}

/// The far field: for each level, each cell's eight shares and four
/// illuminances.
fn far_field(segments: &[Segment], metres: [f32; 2]) -> Vec<u32> {
    let cell = SIDE / FAR as f32;
    let area = cell * metres[0] * cell * metres[1];
    let mut level = vec![[0f32; 12]; FAR * FAR];
    for segment in segments {
        let (a, b) = (segment.a, segment.b);
        let length = ((b[0] - a[0]) * metres[0]).hypot((b[1] - a[1]) * metres[1]);
        // A quarter of a cell at a time along the segment.
        let steps = (length / (0.25 * cell * metres[1])).ceil().max(1.0) as usize;
        let paved = length / steps as f32 * 2.0 * segment.half_width / area;
        for step in 0..steps {
            let along = (step as f32 + 0.5) / steps as f32;
            let p = [a[0] + (b[0] - a[0]) * along, a[1] + (b[1] - a[1]) * along];
            if p[0] < 0.0 || p[1] < 0.0 || p[0] >= SIDE || p[1] >= SIDE {
                continue;
            }
            let index = (p[1] / cell) as usize * FAR + (p[0] / cell) as usize;
            level[index][segment.group + 4 * segment.light as usize] += paved;
            level[index][8 + segment.group] += segment.lumens_per_metre * length / steps as f32 / area;
        }
    }
    let mut words = Vec::new();
    let mut side = FAR;
    loop {
        for shares in &level {
            for half in 0..2 {
                let byte = |n: usize| (shares[half * 4 + n].clamp(0.0, 1.0) * 255.0).round() as u32;
                words.push(byte(0) | byte(1) << 8 | byte(2) << 16 | byte(3) << 24);
            }
            let lit = |n: usize| glow_byte(shares[8 + n], 0) as u32;
            words.push(lit(0) | lit(1) << 8 | lit(2) << 16 | lit(3) << 24);
        }
        if side == 1 {
            return words;
        }
        let half = side / 2;
        level = (0..half * half)
            .map(|n| {
                let (row, column) = (n / half, n % half);
                let mut mean = [0f32; 12];
                for (dr, dc) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    let child = level[(2 * row + dr) * side + 2 * column + dc];
                    for (n, (slot, share)) in mean.iter_mut().zip(child).enumerate() {
                        *slot += if n < 8 { share.min(1.0) } else { share } / 4.0;
                    }
                }
                mean
            })
            .collect();
        side = half;
    }
}

/// The cell a fragment at `at` whose footprint reaches `reach` units
/// from it reads, as the shader finds it: its index, depth and
/// south-west corner.
pub fn cell_at(words: &[u32], at: [f32; 2], reach: f32) -> (usize, usize, [f32; 2]) {
    let mut depth = (64.0 / reach.max(1e-6)).log2().floor().clamp(0.0, DENSE as f32) as usize;
    let side = cell(depth);
    let (column, row) = ((at[0] / side) as usize, (at[1] / side) as usize);
    let mut index = first_cell(depth) + row * (1 << depth) + column;
    let mut lo = [column as f32 * side, row as f32 * side];
    while depth < DEEPEST && margin(depth + 1) >= reach {
        let quarters = words[words[1] as usize + index * CELL_WORDS + 2] as usize;
        if quarters == 0 {
            break;
        }
        depth += 1;
        let side = cell(depth);
        let (column, row) = ((at[0] / side).floor(), (at[1] / side).floor());
        index = quarters + (column as usize & 1) + 2 * (row as usize & 1);
        lo = [column * side, row * side];
    }
    (index, depth, lo)
}

/// The references a cell lists of one kind: 0 segments, 1 sides, 2
/// marks.
pub fn listed(words: &[u32], index: usize, kind: usize) -> &[u32] {
    let at = words[1] as usize + index * CELL_WORDS;
    let counts = words[at + 1];
    let count = |k: usize| [(counts & 1023) as usize, (counts >> 10 & 2047) as usize, (counts >> 21) as usize][k];
    let first = words[2] as usize + words[at] as usize + (0..kind).map(count).sum::<usize>();
    &words[first..first + count(kind)]
}

/// What the shader finds at a point of a table, for a pixel with no
/// size: the widest-ranked segment whose pavement holds the point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub half_width: f32,
    /// Metres from the segment's middle, to its right positive.
    pub offset: f32,
    /// Metres along its way.
    pub along: f32,
    pub attributes: u32,
    pub chain: u32,
}

/// Where the cells of a point are looked up: the point held to the
/// tile, as the shader holds it. A fragment on the edge of a triangle
/// at the tile's edge is shaded a hair outside it.
fn held(at: [f32; 2]) -> [f32; 2] {
    at.map(|v| v.clamp(0.0, SIDE - 1e-3))
}

/// Walks a table as the shader does: the cell of `at` (east and north,
/// 0 to `SIDE`) for a pixel that reaches `reach` units, its segments.
/// `metres` is `metres` of the tile.
pub fn sample(words: &[u32], at: [f32; 2], reach: f32, metres: [f32; 2]) -> Option<Hit> {
    if words[0] == 0 {
        return None;
    }
    let (index, ..) = cell_at(words, held(at), reach.min(REACH));
    let mut best: Option<Hit> = None;
    for reference in listed(words, index, 0) {
        let segment = &words[words[3] as usize + *reference as usize * SEGMENT_WORDS..][..SEGMENT_WORDS];
        let float = |n: usize| f32::from_bits(segment[n]);
        let d = [(at[0] - float(0)) * metres[0], (at[1] - float(1)) * metres[1]];
        let e = [(float(2) - float(0)) * metres[0], (float(3) - float(1)) * metres[1]];
        let length = e[0].hypot(e[1]);
        let along = ((d[0] * e[0] + d[1] * e[1]) / (length * length)).clamp(0.0, 1.0);
        let off = [d[0] - e[0] * along, d[1] - e[1] * along];
        let distance = off[0].hypot(off[1]);
        if distance > float(4) {
            continue;
        }
        let side = if e[0] * d[1] - e[1] * d[0] <= 0.0 { 1.0 } else { -1.0 };
        let hit = Hit { half_width: float(4), offset: side * distance, along: float(5) + along * length, attributes: segment[6], chain: segment[7] & 0x7fff_ffff };
        let rank = |hit: &Hit| hit.attributes >> 16 & 15;
        if best.is_none_or(|best| rank(&hit) > rank(&best)) {
            best = Some(hit);
        }
    }
    best
}

/// Whether the segment from `c` to `p` crosses the side from `a` to
/// `b`, as the shader decides it: each of the four points is on one
/// side of the other line or on the other, a point on a line counting
/// as to its right, so that a corner on the way is crossed once or not
/// at all and never twice.
pub fn crosses(c: [f32; 2], p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> bool {
    let orient = |u: [f32; 2], v: [f32; 2], w: [f32; 2]| (v[0] - u[0]) * (w[1] - u[1]) - (v[1] - u[1]) * (w[0] - u[0]) > 0.0;
    orient(a, b, c) != orient(a, b, p) && orient(c, p, a) != orient(c, p, b)
}

/// The area at a point as the shader finds it, for a pixel that
/// reaches `reach` units: its index plus one, or 0.
pub fn area_at(words: &[u32], at: [f32; 2], reach: f32) -> u32 {
    if words[0] == 0 {
        return 0;
    }
    let (index, depth, lo) = cell_at(words, held(at), reach);
    let reference = words[words[1] as usize + index * CELL_WORDS + 3];
    let which = REFERENCES[(reference >> 24) as usize & 3];
    let side = cell(depth);
    let c = [lo[0] + side * which[0], lo[1] + side * which[1]];
    let mut area = reference & 0xff_ffff;
    for reference in listed(words, index, 1) {
        let s = &words[words[6] as usize + *reference as usize * SIDE_WORDS..][..SIDE_WORDS];
        let float = |n: usize| f32::from_bits(s[n]);
        if crosses(c, at, [float(0), float(1)], [float(2), float(3)]) {
            area ^= s[4];
        }
    }
    area
}

/// The surface of an area of a table, by its index plus one.
pub fn surface_of(words: &[u32], area: u32) -> Option<Surface> {
    (area > 0).then(|| Surface::from_u8((words[words[8] as usize + area as usize - 1] & 15) as u8)).flatten()
}

/// The colour of the uppermost mark at a point as the shader finds it,
/// for a pixel that reaches `reach` units.
pub fn mark_at(words: &[u32], at: [f32; 2], reach: f32) -> Option<crate::tile::Paint> {
    if words[0] == 0 {
        return None;
    }
    let (index, ..) = cell_at(words, held(at), reach);
    listed(words, index, 2)
        .iter()
        .rev()
        .map(|reference| &words[words[7] as usize + *reference as usize * MARK_WORDS..][..MARK_WORDS])
        .find(|m| in_quad(&std::array::from_fn(|n| [f32::from_bits(m[2 * n]) as f64, f32::from_bits(m[2 * n + 1]) as f64]), [at[0] as f64, at[1] as f64]))
        .and_then(|m| crate::tile::Paint::from_u8((m[8] & 15) as u8))
}

/// The shares of a far-field cell: `level` 0 is `FAR` cells a side.
pub fn far(words: &[u32], level: usize, column: usize, row: usize) -> [f32; 8] {
    let before: usize = (0..level).map(|l| (FAR >> l) * (FAR >> l)).sum();
    let side = FAR >> level;
    let at = words[4] as usize + 3 * (before + row * side + column);
    std::array::from_fn(|n| (words[at + n / 4] >> (8 * (n % 4)) & 255) as f32 / 255.0)
}

/// The illuminance of a far-field cell's lit roads for each group, lx.
pub fn far_lit(words: &[u32], level: usize, column: usize, row: usize) -> [f32; 4] {
    let before: usize = (0..level).map(|l| (FAR >> l) * (FAR >> l)).sum();
    let side = FAR >> level;
    let at = words[4] as usize + 3 * (before + row * side + column) + 2;
    std::array::from_fn(|n| glow_value((words[at] >> (8 * n) & 255) as u8, 0))
}

/// What a tile's land sends up at night, lm/m², in cells `FAR >> level`
/// a side (`FAR` and `tile::GLOW` are the same), rows from the south:
/// its lit roads' light and the street lights' of the classes too fine
/// for it, as the ground sends them back
/// (`lighting::GROUND_REFLECTANCE`), and its other light. What the sky's
/// glow is made from (render's glow field).
pub fn upward(words: &[u32], level: usize) -> Vec<f32> {
    const { assert!(FAR == GLOW, "the far field and the land's grid are cells alike") };
    let reflect = crate::lighting::GROUND_REFLECTANCE;
    let side = FAR >> level;
    (0..side * side)
        .map(|n| {
            let (column, row) = (n % side, n / side);
            let roads = if words[0] > 0 && words[4] > 0 { far_lit(words, level, column, row).iter().sum::<f32>() } else { 0.0 };
            let land = glow(words, level, column, row).unwrap_or([0.0; 2]);
            reflect * (roads + land[0]) + land[1]
        })
        .collect()
}

/// The land's light of a cell, `level` 0 being `tile::GLOW` cells a
/// side: the street lights' illuminance, lx, and the other light's
/// exitance, lm/m².
pub fn glow(words: &[u32], level: usize, column: usize, row: usize) -> Option<[f32; 2]> {
    let at = words.get(GLOW_WORD).copied().filter(|&at| at > 0)? as usize;
    let before: usize = (0..level).map(|l| (GLOW >> l) * (GLOW >> l)).sum();
    let word = words[at + before + row * (GLOW >> level) + column];
    Some([glow_value(word as u8, 0), glow_value((word >> 8) as u8, 1)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::class::Class;
    use crate::tile::tests::{apron, line, tile};
    use crate::tile::{FINE, Paint};

    #[test]
    fn a_tile_without_roads_is_a_header() {
        let table = build(&tile(Vec::new()));
        assert_eq!(table.words, empty());
        assert_eq!(sample(&table.words, [10.0, 10.0], 0.0, [9.5, 9.5]), None);
        assert_eq!(area_at(&table.words, [10.0, 10.0], 0.0), 0);
    }

    #[test]
    fn depths_nest() {
        for depth in 0..DEEPEST {
            assert_eq!(cell(depth + 1) * 2.0, cell(depth));
            assert!(margin(depth + 1) <= margin(depth));
        }
        assert_eq!((margin(DENSE), cell(DENSE), first_cell(1), first_cell(2)), (REACH, 8.0, 1, 5));
        assert!((tolerance(13, DENSE) - 0.6).abs() < 0.01, "{}", tolerance(13, DENSE));
        assert_eq!(tolerance(13, DEEPEST), 0.05);
    }

    /// A street 10 m wide across the tile from west to east at a third
    /// of the way up, and a motorway carriageway of 20 m crossing it.
    fn crossing() -> RoadTile {
        let mut motorway = line(Class::Motorway, 20.0, &[[4000, -200], [4000, 5000], [5000, 17000]]);
        motorway.chain = 9;
        motorway.min_level = 7;
        motorway.start = 100.0;
        tile(vec![line(Class::Street, 10.0, &[[-100, 5461], [9000, 5461], [16500, 5461]]), motorway])
    }

    #[test]
    fn the_table_holds_what_the_lines_say() {
        let tile = crossing();
        let metres = metres(&tile);
        let table = build(&tile);
        assert_eq!((table.dropped, table.unclear), (0, 0));
        assert_eq!(table.words[5], 4, "segments");
        let unit = |lattice: f32| lattice * SIDE / UNITS as f32;
        for reach in [0.0, 0.3, 2.0] {
            // On the street, 3 m north of its middle: to the left of a
            // way running east.
            let on_street = sample(&table.words, [unit(12000.0), unit(5461.0) + 3.0 / metres[1]], reach, metres).unwrap();
            assert_eq!((on_street.half_width, on_street.chain), (5.0, 7));
            assert!((on_street.offset + 3.0).abs() < 0.01, "{}", on_street.offset);
            assert!((on_street.along - 12100.0 / 16384.0 * 256.0 * metres[0]).abs() < 0.5);
            // Off it.
            assert_eq!(sample(&table.words, [unit(12000.0), unit(5461.0) + 6.0 / metres[1]], reach, metres), None);
            // Where they cross, the motorway is on top, and its distance
            // along runs on from where the line began.
            let crossed = sample(&table.words, [unit(4000.0), unit(5461.0)], reach, metres).unwrap();
            assert_eq!(crossed.chain, 9);
            assert!(crossed.along > 100.0 + 5000.0 / 16384.0 * 256.0 * metres[1]);
            // East of a way running north is its right.
            let right = sample(&table.words, [unit(4000.0) + 4.0 / metres[0], unit(2000.0)], reach, metres).unwrap();
            assert!((right.offset - 4.0).abs() < 0.01, "{}", right.offset);
        }
    }

    #[test]
    fn every_cell_lists_what_is_within_reach_of_it() {
        // Brute force against the lists: at points all over the tile,
        // the table finds a road exactly where the lines put one.
        let tile = crossing();
        let metres = metres(&tile);
        let table = build(&tile);
        let mut on = 0;
        for j in 0..200 {
            for i in 0..200 {
                let at = [(i as f32 + 0.37) * SIDE / 200.0, (j as f32 + 0.61) * SIDE / 200.0];
                let step = crate::tile::step(tile.id.level);
                let (lat, lon) = (tile.id.south() + (at[1] / SIDE * UNITS as f32) as f64 * step, tile.id.west() + (at[0] / SIDE * UNITS as f32) as f64 * step);
                // Clear of the edge of the pavement, where the table's
                // one scale for the whole tile and the lines' own differ.
                let inside = !tile.near(lat, lon, -0.05).is_empty();
                let outside = tile.near(lat, lon, 0.05).is_empty();
                let hit = sample(&table.words, at, 0.0, metres).is_some();
                assert!(!(inside && !hit) && !(outside && hit), "{at:?}");
                on += hit as usize;
            }
        }
        assert!(on > 300, "{on}");
    }

    /// Every side and mark a pixel's footprint meets is in the list it
    /// reads, at points all over a tile and for pixels of every size.
    #[test]
    fn a_pixel_finds_everything_its_footprint_meets() {
        let tile = apron();
        let table = build(&tile);
        assert_eq!((table.dropped, table.unclear), (0, 0));
        let w = &table.words;
        let sides = (w[7] - w[6]) as usize / SIDE_WORDS;
        let marks = (w[8] - w[7]) as usize / MARK_WORDS;
        assert_eq!((sides, marks), (12, 2));
        let float = |at: usize| f32::from_bits(w[at]);
        let mut checked = 0;
        for reach in [0.001f32, 0.03, 0.2, 1.0, 3.0, 20.0] {
            for j in 0..60 {
                for i in 0..60 {
                    let at = [52.0 + i as f32 * 0.37, 82.0 + j as f32 * 0.41];
                    let (index, depth, _) = cell_at(w, at, reach);
                    assert!(margin(depth) >= reach || depth == 0, "{reach}");
                    let (lo, hi) = ([at[0] - reach, at[1] - reach], [at[0] + reach, at[1] + reach]);
                    let listed_sides = listed(w, index, 1);
                    let area = &tile.areas[0];
                    let version = area.versions.iter().position(|v| v.coarsest as usize <= depth).unwrap();
                    // The sides of the serving version come first in the table.
                    let first = area.versions[..version].iter().map(|v| v.rings.iter().map(Vec::len).sum::<usize>()).sum::<usize>();
                    let count = area.versions[version].rings.iter().map(Vec::len).sum::<usize>();
                    for n in first..first + count {
                        let at = w[6] as usize + n * SIDE_WORDS;
                        if meets([float(at), float(at + 1)], [float(at + 2), float(at + 3)], lo, hi) {
                            assert!(listed_sides.contains(&(n as u32)), "side {n} at {at:?} reach {reach}");
                            checked += 1;
                        }
                    }
                    for (n, mark) in tile.marks.iter().enumerate() {
                        let at = w[7] as usize + n * MARK_WORDS;
                        let corners = std::array::from_fn(|k| [float(at + 2 * k), float(at + 2 * k + 1)]);
                        if mark.coarsest as usize <= depth && quad_meets(&corners, lo, hi) {
                            assert!(listed(w, index, 2).contains(&(n as u32)), "mark {n}");
                            checked += 1;
                        }
                    }
                }
            }
        }
        assert!(checked > 1000, "{checked}");
    }

    #[test]
    fn a_pixel_is_in_the_area_it_is_in() {
        // At points all over the apron and round it, the cell's
        // reference and the sides crossed say what the outline does.
        let tile = apron();
        let table = build(&tile);
        let to_fine = SIDE as f64 / (UNITS as f64 * FINE as f64);
        let (mut paved, mut holes) = (0, 0);
        for reach in [0.0001f32, 0.05, 0.5] {
            for j in 0..160 {
                for i in 0..160 {
                    let at = [55.0 + i as f32 * 0.29, 85.0 + j as f32 * 0.37];
                    let found = area_at(&table.words, at, reach);
                    let (_, depth, _) = cell_at(&table.words, at, reach);
                    let version = tile.areas[0].version(depth as u8).unwrap();
                    let rings: Vec<Vec<[f64; 2]>> = version.rings.iter().map(|r| r.iter().map(|p| [p[0] as f64 * to_fine, p[1] as f64 * to_fine]).collect()).collect();
                    let near = rings.iter().any(|r| (0..r.len()).any(|k| {
                        let (a, b) = (r[k], r[(k + 1) % r.len()]);
                        distance(at, [a[0] as f32, a[1] as f32], [b[0] as f32, b[1] as f32]) < 1e-3
                    }));
                    if near {
                        continue;
                    }
                    let truth = crate::tile::inside(&rings, [at[0] as f64, at[1] as f64]);
                    assert_eq!(found, truth as u32, "{at:?} reach {reach} depth {depth}");
                    paved += truth as usize;
                    holes += (!truth && crate::tile::inside(&rings[..1], [at[0] as f64, at[1] as f64])) as usize;
                }
            }
        }
        assert!(paved > 10_000 && holes > 300, "{paved} {holes}");
        assert_eq!(surface_of(&table.words, 1), Some(Surface::Concrete));
    }

    #[test]
    fn marks_are_where_they_are_drawn() {
        let tile = apron();
        let table = build(&tile);
        let to_fine = SIDE as f64 / (UNITS as f64 * FINE as f64);
        let mut white = 0;
        for j in 0..1200 {
            for i in 0..100 {
                let at = [59.0 + i as f32 * 0.05, 90.0 + j as f32 * 0.005];
                let fine = [at[0] as f64 / to_fine, at[1] as f64 / to_fine];
                let truth = tile.marks.iter().rev().find(|m| in_quad(&m.corners.map(|c| [c[0] as f64, c[1] as f64]), fine)).map(|m| m.paint);
                assert_eq!(mark_at(&table.words, at, 0.001), truth, "{at:?}");
                white += (truth == Some(Paint::White)) as usize;
            }
        }
        assert!(white > 50, "{white}");
    }

    #[test]
    fn the_far_field_holds_the_paved_share_of_the_tile() {
        let tile = crossing();
        let metres = metres(&tile);
        let table = build(&tile);
        // The whole tile, in the coarsest level's one cell: a street of
        // 10 m in the last group to fade (it is two levels below its
        // coarsest), a carriageway of 20 m in the first.
        let whole = far(&table.words, 6, 0, 0);
        let side = [SIDE * metres[0], SIDE * metres[1]];
        let street = 10.0 * side[0] / (side[0] * side[1]);
        assert!((whole[2] - street).abs() < 0.15 * street, "{whole:?} {street}");
        assert!(whole[3] > 1.5 * whole[2] && whole[0] == 0.0 && whole[4..] == [0.0; 4], "{whole:?}");
        // A fine cell on the street is paved over a quarter of it.
        let cell = far(&table.words, 0, 40, 21);
        assert!((cell[2] - 10.0 / (4.0 * metres[1])).abs() < 0.08, "{cell:?}");
    }

    /// A lit street's heads shed their lumens on the cells it crosses;
    /// the land's light comes back from its levels, after the roads, and
    /// in a tile of nothing else.
    #[test]
    fn the_far_field_holds_the_lit_roads_light_and_the_land_its_own() {
        let mut tile = crossing();
        tile.lines[0].lit = true;
        tile.glow = Some(vec![[glow_byte(4.0, 0), glow_byte(1.0, 1), glow_byte(0.5, 2)]; GLOW * GLOW]);
        let metres = metres(&tile);
        let table = build(&tile);
        let street = lighting(Class::Street, tile.jurisdiction).unwrap();
        // The whole tile: the street's lumens over its area.
        let side = [SIDE * metres[0], SIDE * metres[1]];
        let expected = street.lumens_per_metre() * side[0] / (side[0] * side[1]);
        let whole = far_lit(&table.words, 6, 0, 0);
        assert!((whole[2] - expected).abs() < 0.2 * expected + 0.01, "{whole:?} {expected}");
        assert_eq!(whole[3], 0.0);
        let land = glow(&table.words, 0, 10, 10).unwrap();
        assert!((land[0] - 4.0).abs() < 0.2 && (land[1] - 1.0).abs() < 0.05, "{land:?}");
        let coarse = glow(&table.words, 6, 0, 0).unwrap();
        assert!((coarse[0] - 4.0).abs() < 0.2, "{coarse:?}");
        // The lit street's segments say so, and keep their chain.
        let unit = |lattice: f32| lattice * SIDE / UNITS as f32;
        let on_street = sample(&table.words, [unit(12000.0), unit(5461.0)], 0.0, metres).unwrap();
        assert_eq!(on_street.chain, 7);
        // Land's light and nothing else.
        let mut dark = RoadTile::empty(tile.id);
        dark.glow = tile.glow.clone();
        let table = build(&dark);
        assert_eq!(table.words[0], 0);
        assert!((glow(&table.words, 0, 3, 3).unwrap()[1] - 1.0).abs() < 0.05);
        assert!(upward(&table.words, 3).iter().all(|&m| (m - (crate::lighting::GROUND_REFLECTANCE * 4.0 + 1.0)).abs() < 0.1));
        assert_eq!(upward(&table.words, 0).len(), FAR * FAR);
    }
}
