//! A tile of roads as the terrain's shader reads it: one table of
//! 32-bit words (`render/shaders/roads.wgsl` is the reader, and
//! `sample` here its twin for tests).
//!
//! # Coordinates
//!
//! Fragments use east and north coordinates from 0 to 256 within each tile.
//! Every distance in the table uses the terrain sample interval. One northward interval is `spacing` metres.
//!
//! # Cells
//!
//! What a pixel needs is the roads that come within its footprint. So
//! the table is a quadtree of cells: at depth `d` a cell is `cell(d)`
//! units on a side, and lists every road that comes within `margin(d)`
//! units of it, east or north. A fragment whose footprint reaches `h`
//! units from its middle, east and north, reads the deepest cell holding
//! it whose margin is at least `h`. The cells of depths 0 to `DENSE` are
//! all there; below that a cell is divided only where it lists more than
//! `CROWDED` roads, down to `ROADS_DEEPEST`.
//!
//! | depth | cell, units | margin, units | at level 13, m |
//! |-------|-------------|---------------|----------------|
//! | 0     | 256         | 64            | 2,450 and 610  |
//! | 1-4   | halving     | halving       |                |
//! | 5     | 8           | 2             | 77 and 19      |
//! | 6, 7  | 4, 2        | 2             |                |
//!
//! Road lists start at depth 5 with a margin of two units. Larger pixels use the far field.
//! The `landmark_paving` meshes contain airport pavement and markings.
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
//! | 6-8            | zero: where areas' sides, marks and areas were       |
//! | 9              | the number of cells                                  |
//! | 10             | where the land's light begins; 0 for none            |
//! | 11             | zero; the page sets it to 1 where it draws buildings, whose own light is then theirs near the camera (README, "Buildings") |
//! | 12             | where the routes' segments begin; 0 for none         |
//! | 13             | the side traffic keeps to: 0 right, 1 left (`traffic::drive_side`) |
//! | 14             | where the far field's vehicles begin; 0 for none     |
//! | 15             | the metres in a unit east over those in a unit north, f32; not in the file (`near_first`) |
//! | 4 each         | cells: depths 0 to `DENSE` in full, each by rows from the south; then the divided cells' quarters, four together, south-west, south-east, north-west, north-east |
//! | ...            | references: for each cell its segments' indices, in bits 0-15; bits 16-31 a segment's band, not in the file (`Band`) |
//! | 8 each         | segments                                             |
//! | 4 each         | the routes' segments, after the segments             |
//! | 3 each         | the far field: `FAR` by `FAR` cells, then half as many a side, down to one |
//! | 1 each         | the land's light: `tile::GLOW` by `tile::GLOW` cells, then half as many a side, down to one: the street lights' illuminance in the low byte, the other light's exitance in the next, the buildings' share in the third, and the residential share in the fourth, as `tile::glow_byte` |
//! | 3 each         | the far field's vehicles, in the same cells, where the tile has routes; not in the file (`add_vehicles`) |
//!
//! A cell:
//!
//! | word | content                                                      |
//! |------|--------------------------------------------------------------|
//! | 0    | where its references begin, counted from the first          |
//! | 1    | bits 0-9 how many segments; and, not in the file, bits 10-19 how many of them, the first, come within `NEAR` units of the cell, and 20-29 how many do or are lit, which come next (`near_first`); bits 30-31 the cell's depth less `DENSE - 1` where its references have bands (`Band`), or 0 |
//! | 2    | where its quarters begin, or 0 if it is not divided          |
//! | 3    | which of its segments are on a route (`routed`): bit n for its segment n below 31; bit 31 if one from 31 on is |
//!
//! A pixel whose footprint reaches little more than itself needs only
//! the segments near the cell, and by night those whose light may fall on
//! it (`walked`). The others lie too far to cover any of it.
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
//! | 7    | bits 0-15 its chain; 16-30 one more than the number of its route's segment, 0 if it is on no route; 31 whether it is lit (`lighting`) |
//!
//! A route's segment (`traffic`, `tile::Route`):
//!
//! | word | content                                                      |
//! |------|--------------------------------------------------------------|
//! | 0    | the route's key                                              |
//! | 1    | the distance along the route at the segment's beginning, units of 1/65,536 m, modulo 2^32 |
//! | 2    | the distance along the route at its end less that, units of 1/256 m, i32 |
//! | 3    | bits 0-7 the route's class of speed, 8-15 its volume byte; 16-23 the share of that volume each lane of the segment carries, in 255ths, which the reader adds (`add_vehicles`) |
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
//! it, as `tile::glow_byte` encodes it.
//!
//! # The far field's vehicles
//!
//! Where the far field has a pixel, the vehicles come from its cells.
//! The reader of a tile adds them to the table (`add_vehicles`): the
//! table's segments, routes and side give them, and the file stays in
//! its budget. A cell is three words (`encode_vehicles`), low byte
//! first:
//!
//! | word | bytes | content                                               |
//! |------|-------|-------------------------------------------------------|
//! | 0    | 0, 1  | the vehicles on the cell's lanes, a hectare, at an hour share of 1, as an IEEE 754 binary16 |
//! | 0    | 2     | their mean way along the strip's axis, -1 to 1, in 127ths |
//! | 0    | 3     | bits 3-10 of the axis's angle from east, -90° to 90°, in 2048ths of 180° |
//! | 1    | 0-2   | the shares of groups 0 to 2 of fading, in 255ths; group 3 has the rest |
//! | 1    | 3     | the strip's width, as `n`: 4 × 2^(-n/16) times the cell's north side |
//! | 2    | 0, 1  | the strip's middle from the cell's middle, east and north, in 254ths of the cell's sides |
//! | 2    | 2     | the strip's length, as the width                       |
//! | 2    | 3     | bit 0: 1 if this cell or the cell east, north or north-east of it has vehicles; bits 1-3: bits 0-2 of the axis's angle; bits 4-7: how closely their axes of travel keep to the axis, 0 to 1, in 15ths |
//!
//! A lane's vehicles a metre are its volume times the hour share,
//! over its speed (`traffic::density` over `traffic::SLOT`): the mean
//! of the slots. So the far field holds what the near lanes' mean holds,
//! times the hour share, which the shader takes from the frame. The
//! capacity of a lane does not limit it: no class's volume reaches it
//! (`traffic::CAPACITY`).
//!
//! The strip is the rectangle with the vehicles' mean place and their
//! variance along and across (`strip`). Its axis is their mean axis of
//! travel. The shader spreads the cell's vehicles evenly over it. A
//! cell of one road thus lights that road's pavement, not the whole
//! cell. A cell of many roads gets a strip as wide as their spread. The
//! shader reads the four cells nearest the pixel at two levels, and
//! mixes the levels.
//!
//! A vehicle's lamps aim along its way (`traffic`, "Lamps by the
//! view"). The shader takes the cell's ways as spread evenly over an
//! arc about the axis, as wide as their alignment gives
//! (`traffic::spread`), a share one way by the mean way and the rest
//! the other. That is exact for a cell of straight roads, of one bend
//! of even curvature, and of ways spread evenly. The alignment's step,
//! a 15th, is the limit: about 2.5 degrees of arc each side.

use crate::class::Surface;
use crate::lighting::lighting;
use crate::tile::{GLOW, RoadTile, UNITS, glow_byte, glow_value};

/// Units of the shader's coordinates along a tile's side: the terrain
/// grid's cells.
pub const SIDE: f32 = 256.0;

/// How far beyond its own edges a cell lists segments of roads, in
/// samples: a pixel up to twice this across finds all its roads.
pub const REACH: f32 = 2.0;

/// Cells along a side of the far field's finest grid.
pub const FAR: usize = 64;

/// Words to a segment and a cell.
pub const SEGMENT_WORDS: usize = 8;
pub const CELL_WORDS: usize = 4;

const HEADER: usize = 16;

/// Where the table has the ratio of a unit's metres east to north.
const RATIO_WORD: usize = 15;

/// The deepest depth whose cells are all there.
pub const DENSE: usize = 5;

/// The deepest depth that roads alone divide a cell down to: cells of
/// two samples, which a pixel that sees roads is no smaller than a
/// quarter of. Below it a road's segments are few in any cell, and the
/// tables of a city would grow without end.
pub const ROADS_DEEPEST: usize = 7;

/// How many segments a cell may list before it is divided, and the most
/// it can list.
const CROWDED: usize = 24;
const MOST_ROADS: usize = 1023;

/// How near a cell its first segments come, units: those that may cover a
/// pixel that reaches this over `NEAR_SPARE`. Chosen by the time of the
/// ground on the Steam Deck.
pub const NEAR: f32 = 0.5;
/// How much farther than its reach along either axis a pixel is covered
/// from: its footprint square to a road that runs aslant is at most
/// (1 + √2) / 2 of that, and the rest is to spare.
pub const NEAR_SPARE: f32 = 1.25;

/// The fewest segments a cell lists that are worth the time to order: chosen.
const WORTH_ORDER: u32 = 4;

/// Steps of a band's angle over half a turn, and of its place.
const BAND_TURNS: u32 = 128;
const BAND_PLACES: u32 = 32;
const BAND_WIDTHS: u32 = 16;

/// How much the metres in a unit differ over a tile from those in its
/// middle, and more: how much wider a band is than its segment.
const BAND_SPARE: f32 = 1.02;

/// A segment in a cell, in the 16 bits of its reference that its index
/// leaves: a strip that holds all of its pavement in the cell. The shader
/// reads the reference first, and the segment only where a pixel meets the
/// band. Bits 16-19 are how wide it is, 20-24 its place and 25-31 the angle
/// from east of the line square to it. Lengths are units north, from the
/// cell's middle.
///
/// The band is made of the segment's whole line, `normal` and `along`,
/// with the angle rounded: a point of the line in the cell is off by at most
/// the cell's half diagonal times half a step.
struct Band {
    normal: [f32; 2],
    along: f32,
    /// Its angle and its width in the cells of each depth from `DENSE`, as
    /// a reference has them. Width 0 leaves nothing out.
    bits: [u32; ROADS_DEEPEST - DENSE + 1],
}

/// Half a cell's diagonal, units north, and a hair: a pixel at a tile's
/// edge may be that far outside.
fn band_reach(depth: usize, ratio: f32) -> f32 {
    0.5 * cell(depth) * (1.0 + ratio * ratio).sqrt() + 0.01
}

impl Band {
    /// `reaches`: `band_reach` of each depth from `DENSE`. It is quick
    /// rather than exact: no arc tangent or search for each segment.
    fn new(a: [f32; 2], b: [f32; 2], half_width: f32, ratio: f32, reaches: &[f32; ROADS_DEEPEST - DENSE + 1]) -> Band {
        let e = [(b[0] - a[0]) * ratio, b[1] - a[1]];
        let length = (e[0] * e[0] + e[1] * e[1]).sqrt();
        // A segment with no length has no line: all of the cell.
        if !(length > 1e-3) {
            return Band { normal: [0.0; 2], along: 0.0, bits: [0; ROADS_DEEPEST - DENSE + 1] };
        }
        // The line square to it points north, or due east.
        let side = if e[0] < 0.0 { -1.0 / length } else { 1.0 / length };
        let mut normal = [-e[1] * side, e[0] * side];
        let mut turn = (steps_of(normal) + 0.5) as u32;
        if turn >= BAND_TURNS {
            turn = 0;
            normal = normal.map(|v| -v);
        }
        let step = std::f32::consts::PI / BAND_TURNS as f32;
        let bits = reaches.map(|reach| {
            let half = BAND_SPARE * half_width + reach * (0.55 * step + 1.01 / (BAND_PLACES - 1) as f32);
            // Half its width is twice the reach times (1 - width / 16)², as
            // roads.wgsl has it; here turned round, down to a whole step.
            let width = ((1.0 - (0.5 * half / reach).sqrt()) * BAND_WIDTHS as f32 - 1e-3).max(0.0) as u32;
            width << 16 | turn << 25
        });
        Band { normal, along: a[0] * ratio * normal[0] + a[1] * normal[1], bits }
    }

    /// The band's bits in a cell `deeper` depths below `DENSE` about
    /// `middle` (units north).
    #[inline]
    fn bits(&self, deeper: usize, middle: [f32; 2], places: [f32; 2]) -> u32 {
        let place = (self.along - self.normal[0] * middle[0] - self.normal[1] * middle[1]) * places[0] + places[1];
        self.bits[deeper] | (place as u32).min(BAND_PLACES - 1) << 20
    }
}

/// The angle from east of a unit vector that does not point south, in
/// steps of `BAND_TURNS` to half a turn, to a fortieth of a step: the arc
/// tangent's best odd polynomial of the fifth degree up to 45 degrees.
fn steps_of([x, y]: [f32; 2]) -> f32 {
    let steep = y > x.abs();
    let z = if steep { -x / y } else { y / x };
    let arc = z * (0.995354 + z * z * (-0.288679 + z * z * 0.079331)) * (BAND_TURNS as f32 / std::f32::consts::PI);
    if steep {
        arc + 0.5 * BAND_TURNS as f32
    } else if x < 0.0 {
        arc + BAND_TURNS as f32
    } else {
        arc
    }
}

/// The side of a cell at a depth, units.
pub fn cell(depth: usize) -> f32 {
    SIDE / (1u32 << depth) as f32
}

/// How far beyond its edges a cell at a depth lists things, units.
pub fn margin(depth: usize) -> f32 {
    if depth <= DENSE { 64.0 / (1u32 << depth) as f32 } else { cell(depth).min(REACH) }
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
    /// Number of entries omitted because a cell list reached its capacity.
    pub dropped: usize,
    /// Segments of routes that have no route in the table because the
    /// tile has more than `MOST_ROUTE_SEGMENTS`: they carry no traffic.
    pub unrouted: usize,
}

/// The most segments of routes a table holds: bits 16-30 of a
/// segment's last word.
pub const MOST_ROUTE_SEGMENTS: usize = (1 << 15) - 1;

/// The most chains a tile may have: bits 0-15 of a segment's last word.
pub const MOST_CHAINS: u32 = 1 << 16;

/// Where the routes' segments begin, and the side traffic keeps to, in
/// the table's header.
pub const ROUTES_WORD: usize = 12;
pub const SIDE_WORD: usize = 13;
pub const ROUTE_WORDS: usize = 4;

/// Where the far field's vehicles begin in the table's header, and the
/// words of a cell of them.
pub const VEHICLES_WORD: usize = 14;
pub const VEHICLE_WORDS: usize = 3;

/// Square metres to a hectare: the far field's vehicles are counted a
/// hectare, which a 16-bit float holds from a lane of a level-7 tile's
/// coarsest cell to a cell of nothing but lanes.
pub const HECTARE: f32 = 1e4;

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
    /// Its route's segment, as the table holds it.
    route: Option<[u32; ROUTE_WORDS]>,
}

/// Metres to a unit of the shader's coordinates at the tile's middle:
/// east, north.
pub fn metres(tile: &RoadTile) -> [f32; 2] {
    metres_of(tile.id)
}

/// The same, from the tile's id alone.
pub fn metres_of(id: terrain::TileId) -> [f32; 2] {
    let lat = id.south() + id.size() / 2.0;
    crate::tile::metres_per_degree(lat).map(|m| (m * crate::tile::step(id.level) * UNITS as f64 / SIDE as f64) as f32)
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
        for (n, pair) in line.points.windows(2).enumerate() {
            let a = [pair[0][0] as f32 * scale, pair[0][1] as f32 * scale];
            let b = [pair[1][0] as f32 * scale, pair[1][1] as f32 * scale];
            let length = ((b[0] - a[0]) * metres[0]).hypot((b[1] - a[1]) * metres[1]);
            let lighting = line.lit.then(|| lighting(line.class, tile.jurisdiction)).flatten();
            if length > 0.0 {
                assert!(line.chain < MOST_CHAINS, "a chain number is under 2^16");
                let route = line.route.as_ref().map(|route| {
                    let scale = (crate::traffic::UNIT / crate::tile::ROUTE_UNIT) as i64;
                    let begins = (route.along[n] * scale) as u64 as u32;
                    let change = i32::try_from(route.along[n + 1] - route.along[n]).expect("a segment under 8,000 km");
                    [route.key, begins, change as u32, route.speed as u32 | (route.volume as u32) << 8]
                });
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
                    route,
                });
            }
            start += length;
        }
    }
    out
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

}

struct Builder<'a> {
    segments: &'a [Segment],
    metres: [f32; 2],
    roads: Buckets,
    seen: Vec<u32>,
    stamp: u32,
    dropped: usize,
}

/// A cell as it is built.
#[derive(Clone, Default)]
struct Cell {
    roads: Vec<u32>,
    quarters: u32,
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
            for n in self.roads.near([low[0] - grow[0], low[1] - grow[1]], [high[0] + grow[0], high[1] + grow[1]], &mut self.seen, stamp) {
                let s = &self.segments[n as usize];
                let g = [s.half_width / self.metres[0] * 1.02, s.half_width / self.metres[1]];
                if meets(s.a, s.b, [low[0] - g[0], low[1] - g[1]], [high[0] + g[0], high[1] + g[1]]) {
                    out.roads.push(n);
                }
            }
        }
        if out.roads.len() > MOST_ROADS {
            // The widest stay.
            out.roads.sort_by(|a, b| self.segments[*b as usize].half_width.total_cmp(&self.segments[*a as usize].half_width));
            self.dropped += out.roads.len() - MOST_ROADS;
            out.roads.truncate(MOST_ROADS);
            out.roads.sort_unstable();
        }
        out
    }
}

/// The land's light: each level's cells, one word each.
fn glow_levels(glow: &[[u8; 4]]) -> Vec<u32> {
    let mut level: Vec<[f32; 4]> = glow.iter().map(|b| [glow_value(b[0], 0), glow_value(b[1], 1), glow_value(b[2], 2), glow_value(b[3], 3)]).collect();
    let mut side = GLOW;
    let mut words = Vec::new();
    loop {
        words.extend(level.iter().map(|v| glow_byte(v[0], 0) as u32 | (glow_byte(v[1], 1) as u32) << 8 | (glow_byte(v[2], 2) as u32) << 16 | (glow_byte(v[3], 3) as u32) << 24));
        if side == 1 {
            return words;
        }
        let half = side / 2;
        level = (0..half * half)
            .map(|n| {
                let (row, column) = (n / half, n % half);
                let mut mean = [0f32; 4];
                for (dr, dc) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    let child = level[(2 * row + dr) * side + 2 * column + dc];
                    for k in 0..4 {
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

/// Builds a tile's table: its roads, and the land's
/// light after them.
pub fn build(tile: &RoadTile) -> Table {
    let mut table = paved(tile);
    if let Some(glow) = &tile.glow {
        table.words[GLOW_WORD] = table.words.len() as u32;
        table.words.extend(glow_levels(glow));
    }
    table
}

/// The table of a tile's roads.
fn paved(tile: &RoadTile) -> Table {
    let metres = metres(tile);
    let segments = segments(tile);
    if segments.is_empty() {
        return Table { words: empty(), dropped: 0, unrouted: 0 };
    }
    let bounds = |points: &[[f32; 2]]| {
        let lo = points.iter().fold([f32::MAX; 2], |lo, p| [lo[0].min(p[0]), lo[1].min(p[1])]);
        let hi = points.iter().fold([f32::MIN; 2], |hi, p| [hi[0].max(p[0]), hi[1].max(p[1])]);
        (lo, hi)
    };
    let mut builder = Builder {
        segments: &segments,
        metres,
        roads: Buckets::new(segments.iter().map(|s| bounds(&[s.a, s.b]))),
        seen: vec![0; segments.len()],
        stamp: 0,
        dropped: 0,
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
        // `ROADS_DEEPEST`.
        if depth >= DENSE && depth < ROADS_DEEPEST && cells[next].roads.len() > CROWDED {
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

    // The routes' segments, numbered in the order of the segments.
    let mut routes: Vec<u32> = Vec::new();
    let mut unrouted = 0;
    let route_of: Vec<u32> = segments
        .iter()
        .map(|segment| match segment.route {
            Some(words) if routes.len() / ROUTE_WORDS < MOST_ROUTE_SEGMENTS => {
                routes.extend(words);
                (routes.len() / ROUTE_WORDS) as u32
            }
            Some(_) => {
                unrouted += 1;
                0
            }
            None => 0,
        })
        .collect();
    let mut references: Vec<u32> = Vec::new();
    let mut cell_words = Vec::with_capacity(cells.len() * CELL_WORDS);
    for cell in &cells {
        cell_words.extend([references.len() as u32, cell.roads.len() as u32, cell.quarters, routed(cell.roads.iter().map(|&road| route_of[road as usize]))]);
        references.extend(&cell.roads);
    }
    // The segments begin at a multiple of four words (roads.wgsl,
    // `road_quads`), as the header and the cells end at one.
    references.resize(references.len().next_multiple_of(4), 0);
    let cells_at = HEADER;
    let references_at = cells_at + cell_words.len();
    let segments_at = references_at + references.len();
    let routes_at = segments_at + segments.len() * SEGMENT_WORDS;
    let far_at = routes_at + routes.len();
    let mut words = empty();
    words[..10].copy_from_slice(&[1, cells_at as u32, references_at as u32, segments_at as u32, far_at as u32, segments.len() as u32, 0, 0, 0, cells.len() as u32]);
    if !routes.is_empty() {
        words[ROUTES_WORD] = routes_at as u32;
    }
    words[SIDE_WORD] = crate::traffic::drive_side(tile.jurisdiction) as u32;
    words.extend(cell_words);
    words.extend(references);
    for (segment, route) in segments.iter().zip(&route_of) {
        words.extend([
            segment.a[0].to_bits(),
            segment.a[1].to_bits(),
            segment.b[0].to_bits(),
            segment.b[1].to_bits(),
            segment.half_width.to_bits(),
            segment.start.to_bits(),
            segment.attributes,
            segment.chain | route << 16,
        ]);
    }
    words.extend(routes);
    words.extend(far_field(&segments, metres));
    Table { words, dropped: builder.dropped, unrouted }
}

/// Which of a cell's segments are on a route, as its word 3 holds it: bit
/// n for its segment n below 31, and bit 31 if one from 31 on is. `routes`
/// gives each segment's route segment, 0 for none.
/// The shader walks only these for the vehicles (roads.wgsl,
/// `road_vehicles`).
fn routed(routes: impl Iterator<Item = u32>) -> u32 {
    routes.enumerate().filter(|&(_, route)| route > 0).fold(0, |mask, (n, _)| mask | 1 << n.min(31))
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

/// Puts each cell's segments in the order in which the shader leaves off:
/// the near ones, the lit ones, the others, each in the order they had, and
/// their numbers in the cell's word 1. A segment is near if its box is. The
/// browser reads a tile on the thread that draws, so this is quick: it
/// leaves out the cells and the lists that gain nothing. The file would be a
/// ninth larger in this order. Each near reference of an ordered cell gets
/// its segment's band (`Band`).
pub fn near_first(words: &mut [u32], id: terrain::TileId) {
    if words.len() < HEADER || words[0] == 0 {
        return;
    }
    let metres = metres_of(id);
    let ratio = metres[0] / metres[1];
    words[RATIO_WORD] = ratio.to_bits();
    let (cells_at, references_at, segments_at, words_of_segments) = (words[1] as usize, words[2] as usize, words[3] as usize, words[5] as usize * SEGMENT_WORDS);
    let (cells, rest) = words.split_at_mut(references_at);
    let (references, segments) = rest.split_at_mut(segments_at - references_at);
    // Each segment's box, with its pavement and `NEAR` about it: its west,
    // south, east and north, the last two with their signs turned; then
    // its last word.
    let boxes: Vec<([f32; 4], u32)> = segments[..words_of_segments]
        .chunks_exact(SEGMENT_WORDS)
        .map(|s| {
            let float = |n: usize| f32::from_bits(s[n]);
            let g = [NEAR + float(4) / metres[0] * 1.02, NEAR + float(4) / metres[1]];
            let (w, e, south, n) = (float(0).min(float(2)), float(0).max(float(2)), float(1).min(float(3)), float(1).max(float(3)));
            ([w - g[0], south - g[1], -(e + g[0]), -(n + g[1])], s[7])
        })
        .collect();
    // An index has 16 bits: `MOST_BYTES` holds no more segments.
    const { assert!(MOST_BYTES / 4 / SEGMENT_WORDS <= 1 << 16) };
    let reaches = std::array::from_fn(|n| band_reach(DENSE + n, ratio));
    let bands: Vec<Band> = segments[..words_of_segments]
        .chunks_exact(SEGMENT_WORDS)
        .map(|s| {
            let float = |n: usize| f32::from_bits(s[n]);
            Band::new([float(0), float(1)], [float(2), float(3)], float(4) / metres[1], ratio, &reaches)
        })
        .collect();
    // What takes a distance from a cell's middle to a band's place, rounded.
    let places: [[f32; 2]; ROADS_DEEPEST - DENSE + 1] = std::array::from_fn(|n| {
        let half = 0.5 * (BAND_PLACES - 1) as f32;
        [half / reaches[n], half + 0.5]
    });
    let dense = 1usize << DENSE;
    let mut left: Vec<(usize, usize, [f32; 2])> =
        (0..dense * dense).map(|n| (first_cell(DENSE) + n, DENSE, [n % dense, n / dense].map(|k| k as f32 * cell(DENSE)))).collect();
    let mut others = [[0u32; MOST_ROADS + 1]; 2];
    while let Some((index, depth, lo)) = left.pop() {
        let words = &mut cells[cells_at + index * CELL_WORDS..][..CELL_WORDS];
        let count = words[1] & 1023;
        let side = cell(depth);
        // A divided cell is read by no pixel that leaves any out.
        if words[2] != 0 {
            let half = cell(depth + 1);
            left.extend((0..4).map(|k| (words[2] as usize + k, depth + 1, [lo[0] + (k & 1) as f32 * half, lo[1] + (k >> 1) as f32 * half])));
        }
        if words[2] != 0 || count < WORTH_ORDER {
            words[1] = count | count << 10 | count << 20;
            continue;
        }
        let listed = &mut references[words[0] as usize..][..count as usize];
        let bounds = [lo[0] + side, lo[1] + side, -lo[0], -lo[1]];
        // Each of the three kinds is written at its end, and only the kind
        // that a segment is of grows: no branch to guess.
        let (mut near, mut lit, mut unlit, mut routes) = (0, 0, 0, 0u32);
        let middle = [(lo[0] + 0.5 * side) * ratio, lo[1] + 0.5 * side];
        for k in 0..listed.len() {
            let n = listed[k];
            let (at, last) = boxes[n as usize];
            let is_near = (at[0] <= bounds[0]) & (at[1] <= bounds[1]) & (at[2] <= bounds[2]) & (at[3] <= bounds[3]);
            let is_lit = !is_near & (last >> 31 == 1);
            listed[near] = n;
            others[0][lit & 1023] = n;
            others[1][unlit & 1023] = n;
            near += is_near as usize;
            lit += is_lit as usize;
            unlit += (!is_near & !is_lit) as usize;
            routes |= last >> 16 & 0x7fff;
        }
        listed[near..near + lit].copy_from_slice(&others[0][..lit]);
        listed[near + lit..].copy_from_slice(&others[1][..unlit]);
        // Only a small pixel by day looks at the bands, and it walks only
        // the near ones: the others' are 0, which leaves nothing out.
        for reference in &mut listed[..near] {
            *reference |= bands[*reference as usize].bits(depth - DENSE, middle, places[depth - DENSE]);
        }
        words[1] = count | (near as u32) << 10 | ((near + lit) as u32) << 20 | ((depth + 1 - DENSE) as u32) << 30;
        if routes != 0 {
            words[3] = routed(listed.iter().map(|&n| boxes[(n & 0xffff) as usize].1 >> 16 & 0x7fff));
        }
    }
}

/// Adds the far field's vehicles (`# The far field's vehicles`) to a
/// table of the tile `id`, after its last section, if it has routes.
/// They come from the table's segments, routes and side alone, so the
/// tile's file does not hold them.
pub fn add_vehicles(words: &mut Vec<u32>, id: terrain::TileId) {
    if words.len() < HEADER || words[0] == 0 || words[ROUTES_WORD] == 0 {
        return;
    }
    let side = if words[SIDE_WORD] == crate::traffic::Side::Left as u32 { crate::traffic::Side::Left } else { crate::traffic::Side::Right };
    share_lanes(words, metres_of(id));
    let vehicles = far_vehicles(words, metres_of(id), side);
    words[VEHICLES_WORD] = words.len() as u32;
    words.extend(vehicles);
}

/// A route carries the same vehicles along its length: where it widens,
/// as at a toll plaza, its lanes share them. A route's volume is a
/// lane's where it has its usual lanes a way: the count over most of
/// its length in the tile. A segment with more lanes a way gives each
/// the usual count's share; one with fewer keeps the lane's volume.
/// Writes that share into bits 16-23 of each segment's route word 3,
/// in 255ths.
fn share_lanes(words: &mut [u32], metres: [f32; 2]) {
    use std::collections::HashMap;
    let (segments_at, count, routes_at) = (words[3] as usize, words[5] as usize, words[ROUTES_WORD] as usize);
    // Each segment's route entry, its route's key, its lanes a way and
    // its length, m.
    let pieces: Vec<(usize, u32, u32, f64)> = words[segments_at..segments_at + count * SEGMENT_WORDS]
        .chunks_exact(SEGMENT_WORDS)
        .filter_map(|segment| {
            let entry = (segment[7] >> 16 & 0x7fff) as usize;
            if entry == 0 {
                return None;
            }
            let at = routes_at + (entry - 1) * ROUTE_WORDS;
            let float = |n: usize| f32::from_bits(segment[n]);
            let length = (((float(2) - float(0)) * metres[0]) as f64).hypot(((float(3) - float(1)) * metres[1]) as f64);
            let (lanes, one_way) = ((segment[6] >> 4 & 15).max(1), segment[6] >> 8 & 1 == 1);
            let each = if one_way { lanes } else { (lanes / 2).max(1) };
            Some((at, words[at], each, length))
        })
        .collect();
    let mut lengths: HashMap<u32, HashMap<u32, f64>> = HashMap::new();
    for &(_, key, each, length) in &pieces {
        *lengths.entry(key).or_default().entry(each).or_default() += length;
    }
    let usual: HashMap<u32, u32> = lengths
        .into_iter()
        .map(|(key, counts)| (key, counts.into_iter().max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0))).map_or(1, |c| c.0)))
        .collect();
    for (at, key, each, _) in pieces {
        let share = (usual[&key] as f64 / each as f64).min(1.0);
        words[at + 3] = words[at + 3] & !(255 << 16) | ((share * 255.0).round().max(1.0) as u32) << 16;
    }
}

/// The share of its route's lane volume each lane of a segment carries
/// (`share_lanes`): 1 where the table has none.
pub fn lane_share(route_word: u32) -> f64 {
    match route_word >> 16 & 255 {
        0 => 1.0,
        byte => byte as f64 / 255.0,
    }
}

/// For each level of the far field, each cell's vehicles a hectare in
/// each group of fading, and their ways. A segment without a route, or
/// whose route does not move along it, has no vehicles, as in
/// roads.wgsl's `road_traffic`.
fn far_vehicles(words: &[u32], metres: [f32; 2], side: crate::traffic::Side) -> Vec<u32> {
    use crate::traffic;
    let cell = SIDE / FAR as f32;
    let area = cell * metres[0] * cell * metres[1];
    // Four groups and the ways east and north, a hectare; then the
    // vehicles, and their sums of place and of place squared, m from
    // the tile's south-west corner (`Moments`); and of their axes'
    // doubled angle's cosine and sine, which a way and its opposite
    // share.
    let mut level = vec![[0f64; 14]; FAR * FAR];
    let speeds: Vec<f64> = (0..traffic::SPEED_CLASSES as u32).map(traffic::speed).collect();
    let mut cuts: Vec<f32> = Vec::new();
    // The vehicles a metre of each lane and their way, as the last segment
    // had them: the segments of a road follow each other.
    let (mut of, mut carried): (_, Vec<(f64, f64)>) = (None, Vec::new());
    let (segments_at, count, routes_at) = (words[3] as usize, words[5] as usize, words[ROUTES_WORD] as usize);
    for segment in words[segments_at..segments_at + count * SEGMENT_WORDS].chunks_exact(SEGMENT_WORDS) {
        let route = (segment[7] >> 16 & 0x7fff) as usize;
        if route == 0 {
            continue;
        }
        let route = &words[routes_at + (route - 1) * ROUTE_WORDS..routes_at + route * ROUTE_WORDS];
        if route[2] == 0 {
            continue;
        }
        let float = |n: usize| f32::from_bits(segment[n]);
        let (a, b, half_width, attributes) = ([float(0), float(1)], [float(2), float(3)], float(4), segment[6]);
        let group = ((attributes >> 12 & 15) as usize).min(3);
        let e = [(b[0] - a[0]) * metres[0], (b[1] - a[1]) * metres[1]];
        let length = e[0].hypot(e[1]);
        if length <= 0.0 {
            continue;
        }
        let tangent = [e[0] / length, e[1] / length];
        let lanes = ((attributes >> 4) & 15).max(1);
        let one_way = (attributes >> 8) & 1 == 1;
        let (speed, volume, share) = (route[3] & 255, (route[3] >> 8) as u8, lane_share(route[3]));
        // Vehicles a metre of the segment at an hour share of 1, and
        // the same times their way.
        let (mut each, mut way) = (0f64, [0f64; 2]);
        let key = (lanes, one_way, route[3]);
        if of != Some(key) {
            of = Some(key);
            let volume = traffic::volume_of(volume) * share / 3600.0;
            carried.clear();
            carried.extend(traffic::lanes(lanes, one_way, half_width, [0.0; 2], side).iter().map(|lane| (volume / speeds[traffic::lane_class(speed, lane.lane) as usize], lane.travel as f64)));
        }
        for &(per_metre, travel) in &carried {
            each += per_metre;
            way[0] += per_metre * travel * tangent[0] as f64;
            way[1] += per_metre * travel * tangent[1] as f64;
        }
        // The segment cut where it crosses the cells' edges: each piece
        // in one cell, all its length there.
        cuts.clear();
        cuts.extend([0.0, 1.0]);
        for axis in 0..2 {
            let (from, to) = (a[axis].min(b[axis]), a[axis].max(b[axis]));
            let mut edge = (from / cell).ceil() * cell;
            while edge < to {
                cuts.push((edge - a[axis]) / (b[axis] - a[axis]));
                edge += cell;
            }
        }
        cuts.sort_by(f32::total_cmp);
        for pair in cuts.windows(2) {
            let along = 0.5 * (pair[0] + pair[1]);
            let p = [a[0] + (b[0] - a[0]) * along, a[1] + (b[1] - a[1]) * along];
            if p[0] < 0.0 || p[1] < 0.0 || p[0] >= SIDE || p[1] >= SIDE {
                continue;
            }
            let piece = ((pair[1] - pair[0]) * length) as f64;
            let per_area = piece / area as f64 * HECTARE as f64;
            let at = &mut level[(p[1] / cell) as usize * FAR + (p[0] / cell) as usize];
            at[group] += each * per_area;
            at[4] += way[0] * per_area;
            at[5] += way[1] * per_area;
            // The piece's vehicles spread evenly along it and across its
            // pavement: a variance of length²/12 along, half width²/3
            // across.
            let (m, t) = ([(p[0] * metres[0]) as f64, (p[1] * metres[1]) as f64], [tangent[0] as f64, tangent[1] as f64]);
            let (along, across) = (piece * piece / 12.0, (half_width * half_width) as f64 / 3.0);
            let spread = |i: usize, j: usize| along * t[i] * t[j] + across * [-t[1], t[0]][i] * [-t[1], t[0]][j];
            let vehicles = each * piece;
            at[6] += vehicles;
            at[7] += vehicles * m[0];
            at[8] += vehicles * m[1];
            at[9] += vehicles * (m[0] * m[0] + spread(0, 0));
            at[10] += vehicles * (m[0] * m[1] + spread(0, 1));
            at[11] += vehicles * (m[1] * m[1] + spread(1, 1));
            at[12] += vehicles * (t[0] * t[0] - t[1] * t[1]);
            at[13] += vehicles * 2.0 * t[0] * t[1];
        }
    }
    let mut words = Vec::with_capacity((FAR * FAR * 4 - 1) / 3 * VEHICLE_WORDS);
    let nothing = encode_vehicles(&[0.0; 14], [0.0; 7]);
    let mut side = FAR;
    loop {
        let size = [(SIDE / side as f32 * metres[0]) as f64, (SIDE / side as f32 * metres[1]) as f64];
        // Whether the four cells from each, east and north, have any
        // vehicles: the shader reads that once, and no more where they
        // have none.
        let any = |column: usize, row: usize| column < side && row < side && level[row * side + column][6] > 0.0;
        for (n, v) in level.iter().enumerate() {
            let middle = [((n % side) as f64 + 0.5) * size[0], ((n / side) as f64 + 0.5) * size[1]];
            let (column, row) = (n % side, n / side);
            let block = any(column, row) || any(column + 1, row) || any(column, row + 1) || any(column + 1, row + 1);
            let mut cell = if v[6] > 0.0 { encode_vehicles(v, strip(v, middle, size)) } else { nothing };
            cell[2] |= (block as u32) << 24;
            words.extend(cell);
        }
        if side == 1 {
            return words;
        }
        let half = side / 2;
        level = (0..half * half)
            .map(|n| {
                let (row, column) = (n / half, n % half);
                let mut sum = [0f64; 14];
                for (dr, dc) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    for (k, (slot, value)) in sum.iter_mut().zip(level[(2 * row + dr) * side + 2 * column + dc]).enumerate() {
                        // Means a hectare over four cells; sums as they are.
                        *slot += if k < 6 { value / 4.0 } else { value };
                    }
                }
                sum
            })
            .collect();
        side = half;
    }
}

/// The strip that holds a cell's vehicles (`# The far field's
/// vehicles`): the rectangle with their mean place and their variance
/// along and across its principal axes, which carries them evenly. A
/// cell of one road gets that road's pavement; a cell of many gets a
/// strip as wide as their spread. Its axis is the vehicles' mean axis
/// of travel, where they have one, and else the long axis of their
/// spread. `v` is the cell's sums, `middle` its middle and `size` its
/// sides, m. The middle's offset and the length and width are in units
/// of the cell's sides, the axis as a unit vector; last, how closely
/// the vehicles keep to the axis (`FarVehicles::aligned`). All zero for
/// a cell without vehicles.
fn strip(v: &[f64; 14], middle: [f64; 2], size: [f64; 2]) -> [f64; 7] {
    let vehicles = v[6];
    if vehicles <= 0.0 {
        return [0.0; 7];
    }
    let mean = [v[7] / vehicles, v[8] / vehicles];
    let (a, b, c) = (v[9] / vehicles - mean[0] * mean[0], v[10] / vehicles - mean[0] * mean[1], v[11] / vehicles - mean[1] * mean[1]);
    let aligned = (v[12].hypot(v[13]) / vehicles).min(1.0);
    let angle = if aligned > 1e-6 { 0.5 * v[13].atan2(v[12]) } else { 0.5 * (2.0 * b).atan2(a - c) };
    let (cos, sin) = (angle.cos(), angle.sin());
    // A uniform spread over a length L has a variance of L²/12.
    let along = a * cos * cos + 2.0 * b * cos * sin + c * sin * sin;
    let across = a * sin * sin - 2.0 * b * cos * sin + c * cos * cos;
    let long = (12.0 * along.max(0.0)).sqrt();
    let wide = (12.0 * across.max(0.0)).sqrt();
    [(mean[0] - middle[0]) / size[0], (mean[1] - middle[1]) / size[1], cos, sin, long / size[1], wide / size[1], aligned]
}

/// A float as the bits of the nearest IEEE 754 binary16, ties to even;
/// beyond its largest finite value, that value.
pub fn f16_bits(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let magnitude = v.abs();
    if magnitude.is_nan() {
        return sign | 0x7e00;
    }
    if magnitude >= 65520.0 {
        return sign | 0x7bff;
    }
    // Below the smallest normal, 2^-14, the steps are 2^-24.
    if magnitude < 6.103_515_6e-5 {
        let steps = magnitude * 16_777_216.0;
        let whole = steps.round_ties_even();
        return sign | whole as u16;
    }
    let exponent = ((bits >> 23) & 0xff) as i32 - 127;
    let mantissa = bits & 0x7f_ffff;
    // Keep 10 bits of the mantissa, rounding the 13 dropped to even.
    let kept = mantissa >> 13;
    let dropped = mantissa & 0x1fff;
    let mut half = (((exponent + 15) as u32) << 10) | kept;
    if dropped > 0x1000 || (dropped == 0x1000 && kept & 1 == 1) {
        half += 1;
    }
    sign | half as u16
}

/// The float a binary16's bits stand for.
pub fn f16_value(bits: u16) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = ((bits >> 10) & 31) as i32;
    let mantissa = (bits & 1023) as f32;
    sign * match exponent {
        0 => mantissa * (-24f32).exp2(),
        31 => if mantissa == 0.0 { f32::INFINITY } else { f32::NAN },
        _ => (1.0 + mantissa / 1024.0) * ((exponent - 15) as f32).exp2(),
    }
}

/// A cell of the far field's vehicles, as the shader reads it
/// (`# The far field's vehicles`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FarVehicles {
    /// Vehicles a hectare at an hour share of 1, for each group of
    /// fading.
    pub groups: [f32; 4],
    /// Their mean way along the strip's axis, -1 to 1.
    pub way: f32,
    /// The strip's axis, east and north, a unit vector.
    pub axis: [f32; 2],
    /// How closely the vehicles' axes of travel keep to the strip's
    /// axis, 0 to 1, in 15ths: the length of the mean of their doubled
    /// angles' unit vectors. 1 where they all go along it one way or
    /// the other. Fifteen times it is the row of `traffic::lamp_table`.
    pub aligned: f32,
    /// The strip's middle from the cell's middle, in cell sides, east
    /// and north.
    pub middle: [f32; 2],
    /// The strip's length and width, in the cell's north side.
    pub length: f32,
    pub width: f32,
    /// Whether this cell or the cell east, north or north-east of it
    /// has vehicles.
    pub block: bool,
}

/// The longest and widest strip, in cell sides, and the steps of their
/// bytes: 16 to a halving.
const STRIP_MOST: f64 = 4.0;
const STRIP_STEPS: f64 = 16.0;

fn snorm(x: f64) -> u32 {
    ((x.clamp(-1.0, 1.0) * 127.0).round() as i8) as u8 as u32
}

fn unsnorm(byte: u32) -> f32 {
    ((byte & 255) as u8 as i8 as f32 / 127.0).max(-1.0)
}

fn extent_byte(x: f64) -> u32 {
    if x <= 0.0 { 255 } else { (-STRIP_STEPS * (x / STRIP_MOST).log2()).round().clamp(0.0, 255.0) as u32 }
}

fn extent_value(byte: u32) -> f32 {
    (STRIP_MOST * (-((byte & 255) as f64) / STRIP_STEPS).exp2()) as f32
}

/// A cell's three words from its sums and its strip (`strip`).
fn encode_vehicles(v: &[f64; 14], strip: [f64; 7]) -> [u32; 3] {
    let [x, y, east, north, length, width, aligned] = strip;
    let total: f64 = v[..4].iter().sum();
    // The groups' shares in 255ths, the remainders to the largest
    // fractions, so that they add to 255; the last share is the rest.
    let mut shares = [0u32; 4];
    if total > 0.0 {
        let exact = [0, 1, 2, 3].map(|g| v[g] / total * 255.0);
        for (share, e) in shares.iter_mut().zip(&exact) {
            *share = e.floor() as u32;
        }
        let mut order = [0, 1, 2, 3];
        order.sort_by(|&i, &j| (exact[j] - exact[j].floor()).total_cmp(&(exact[i] - exact[i].floor())));
        for &i in order.iter().take((255 - shares.iter().sum::<u32>()) as usize) {
            shares[i] += 1;
        }
    }
    let way = if total > 0.0 { (v[4] * east + v[5] * north) / total } else { 0.0 };
    let angle = north.atan2(east);
    // The axis has no sense: from -π/2 to π/2, where the two ends are
    // one. In 2048ths: a lamp's light falls by a quarter in a degree
    // off its axis (roads.wgsl, `traffic_shown`).
    let angle = ((angle / std::f64::consts::PI + 0.5) * 2048.0).round().rem_euclid(2048.0) as u32;
    [
        u32::from(f16_bits(total as f32)) | snorm(way) << 16 | (angle >> 3) << 24,
        shares[0] | shares[1] << 8 | shares[2] << 16 | extent_byte(width) << 24,
        snorm(2.0 * x) | snorm(2.0 * y) << 8 | extent_byte(length) << 16 | (angle & 7) << 25 | ((aligned * 15.0).round() as u32) << 28,
    ]
}

/// The far field's vehicles of a cell, `level` 0 being `FAR` cells a
/// side, as the shader reads them. None where the table has no routes.
pub fn far_vehicles_at(words: &[u32], level: usize, column: usize, row: usize) -> Option<FarVehicles> {
    let at = words.get(VEHICLES_WORD).copied().filter(|&at| at > 0)? as usize;
    let before: usize = (0..level).map(|l| (FAR >> l) * (FAR >> l)).sum();
    let at = at + VEHICLE_WORDS * (before + row * (FAR >> level) + column);
    let [w0, w1, w2] = [words[at], words[at + 1], words[at + 2]];
    let total = f16_value(w0 as u16);
    let share = |n: u32| (w1 >> (8 * n) & 255) as f32 / 255.0;
    let shares = [share(0), share(1), share(2), (1.0 - share(0) - share(1) - share(2)).max(0.0)];
    let angle = ((w0 >> 24) * 8 + (w2 >> 25 & 7)) as f32 / 2048.0 * std::f32::consts::PI - std::f32::consts::FRAC_PI_2;
    Some(FarVehicles {
        groups: shares.map(|s| s * total),
        way: unsnorm(w0 >> 16),
        axis: [angle.cos(), angle.sin()],
        middle: [0.5 * unsnorm(w2), 0.5 * unsnorm(w2 >> 8)],
        length: extent_value(w2 >> 16),
        width: extent_value(w1 >> 24),
        aligned: (w2 >> 28) as f32 / 15.0,
        block: w2 >> 24 & 1 == 1,
    })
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
    while depth < ROADS_DEEPEST && margin(depth + 1) >= reach {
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

/// The segments a cell lists: their indices in the low 16 bits.
pub fn listed(words: &[u32], index: usize) -> &[u32] {
    let at = words[1] as usize + index * CELL_WORDS;
    let first = words[2] as usize + words[at] as usize;
    &words[first..first + (words[at + 1] & 1023) as usize]
}

/// How many of a cell's segments, the first, the shader walks for a pixel
/// that reaches `reach` units: `count` is the cell's word 1,
/// once `near_first` has been over the table.
pub fn walked(count: u32, reach: f32, night: bool) -> usize {
    let first = if reach * NEAR_SPARE > NEAR { 0 } else if night { 20 } else { 10 };
    (count >> first & 1023) as usize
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
    /// Its route, if it is on one.
    pub route: Option<RouteAt>,
}

/// A point's place on a route, as the shader works it out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouteAt {
    pub key: u32,
    /// The distance along the route, units of `traffic::UNIT`, modulo 2^32.
    pub s: u32,
    /// Metres of route to a metre along the segment: negative where the
    /// route runs against the segment's points.
    pub stretch: f32,
    pub speed: u32,
    pub volume: u8,
}

/// The place on its route of a point `fraction` of the way along a
/// segment whose route's segment is `words`, `length` metres long.
pub fn route_at(words: &[u32], fraction: f32, length: f32) -> RouteAt {
    let change = words[2] as i32;
    let s = words[1].wrapping_add(((fraction * change as f32) as i32).wrapping_mul(256) as u32);
    RouteAt { key: words[0], s, stretch: change as f32 / 256.0 / length.max(1e-6), speed: words[3] & 255, volume: (words[3] >> 8) as u8 }
}

/// Where the cells of a point are looked up: the point held to the
/// tile, as the shader holds it. A fragment on the edge of a triangle
/// at the tile's edge is shaded a hair outside it.
fn held(at: [f32; 2]) -> [f32; 2] {
    at.map(|v| v.clamp(0.0, SIDE - 1e-3))
}

/// Walks a table as the shader does: the cell of `at` (east and north,
/// 0 to `SIDE`) for a pixel that reaches `reach` units, its segments.
/// `metres` is `metres` of the tile. All of its segments: those that the
/// shader leaves out (`walked`) do not hold the point.
pub fn sample(words: &[u32], at: [f32; 2], reach: f32, metres: [f32; 2]) -> Option<Hit> {
    if words[0] == 0 {
        return None;
    }
    let (index, ..) = cell_at(words, held(at), reach.min(REACH));
    let mut best: Option<Hit> = None;
    for reference in listed(words, index) {
        let segment = &words[words[3] as usize + (*reference & 0xffff) as usize * SEGMENT_WORDS..][..SEGMENT_WORDS];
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
        let entry = (segment[7] >> 16 & 0x7fff) as usize;
        let route = (entry > 0).then(|| route_at(&words[words[ROUTES_WORD] as usize + (entry - 1) * ROUTE_WORDS..][..ROUTE_WORDS], along, length));
        let hit = Hit { half_width: float(4), offset: side * distance, along: float(5) + along * length, attributes: segment[6], chain: segment[7] & 0xffff, route };
        let rank = |hit: &Hit| hit.attributes >> 16 & 15;
        if best.is_none_or(|best| rank(&hit) > rank(&best)) {
            best = Some(hit);
        }
    }
    best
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
    use crate::tile::tests::{line, tile};

    #[test]
    fn a_tile_without_roads_is_a_header() {
        let table = build(&tile(Vec::new()));
        assert_eq!(table.words, empty());
        assert_eq!(sample(&table.words, [10.0, 10.0], 0.0, [9.5, 9.5]), None);
    }

    #[test]
    fn depths_nest() {
        for depth in 0..ROADS_DEEPEST {
            assert_eq!(cell(depth + 1) * 2.0, cell(depth));
            assert!(margin(depth + 1) <= margin(depth));
        }
        assert_eq!((margin(DENSE), cell(DENSE), first_cell(1), first_cell(2)), (REACH, 8.0, 1, 5));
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
        assert_eq!(table.dropped, 0);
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

    #[test]
    fn a_bands_angle_is_the_segments() {
        for n in 0..1000 {
            let angle = n as f32 / 1000.0 * std::f32::consts::PI;
            let steps = steps_of([angle.cos(), angle.sin()]);
            assert!((steps - n as f32 * 0.128).abs() < 0.04, "{angle}: {steps}");
        }
    }

    /// Half the width of a band, units north: twice the cell's half diagonal
    /// `reach` for 0, which leaves nothing out, and finer steps for narrow ones.
    fn band_half(width: u32, reach: f32) -> f32 {
        let share = 1.0 - width as f32 / BAND_WIDTHS as f32;
        2.0 * reach * share * share
    }

    /// Whether the shader reads the segment of `reference` by day, for a
    /// pixel of `sides`, units, at `at`: as `roads` in roads.wgsl has it.
    fn meets(words: &[u32], counts: u32, reference: u32, at: [f32; 2], sides: [[f32; 2]; 2], metres: [f32; 2]) -> bool {
        let depth = (counts >> 30) as usize;
        if depth == 0 {
            return true;
        }
        let ratio = f32::from_bits(words[RATIO_WORD]);
        let side = cell(depth + DENSE - 1);
        let from = held(at).map(|v| v - ((v / side).floor() + 0.5) * side);
        let reach = 0.5 * side * (1.0 + ratio * ratio).sqrt() + 0.01;
        let pixel = 0.51 * sides.iter().map(|v| (v[0] * metres[0]).hypot(v[1] * metres[1])).sum::<f32>() / metres[1] + 1e-3;
        let turn = (reference >> 25) as f32 * std::f32::consts::PI / 128.0;
        let place = ((reference >> 20 & 31) as f32 * (2.0 / 31.0) - 1.0) * reach;
        (from[0] * ratio * turn.cos() + from[1] * turn.sin() - place).abs() <= band_half(reference >> 16 & 15, reach) + pixel
    }

    /// A pixel that walks fewer of a cell's segments misses none that
    /// covers any of it, whatever its shape: every segment left out is
    /// farther than the pixel's footprint square to it.
    #[test]
    fn a_segment_not_walked_covers_none_of_the_pixel() {
        let mut lines = Vec::new();
        for n in 0..40 {
            let mut across = line(Class::Street, 4.0 + (n % 5) as f64 as f32, &[[n * 90, 3000], [n * 130 + 40, 7000]]);
            across.lit = n % 3 == 0;
            lines.push(across);
        }
        let tile = tile(lines);
        let metres = metres(&tile);
        let mut table = build(&tile);
        let built = table.words.clone();
        near_first(&mut table.words, tile.id);
        let words = &table.words;
        let (mut left_out, mut lit, mut read, mut missed) = (0, 0, 0, 0);
        for n in 0..4000u32 {
            let random = |k: u32| (n.wrapping_mul(8).wrapping_add(k).wrapping_mul(0x9e37_79b1) >> 8) as f32 / 16_777_216.0;
            let at = [random(0) * 90.0, 40.0 + random(1) * 75.0];
            let sides = [[random(2) - 0.5, random(3) - 0.5], [random(4) - 0.5, random(5) - 0.5]].map(|v| v.map(|x| x * 0.8));
            let reach = 0.5 * (sides[0][0].abs() + sides[1][0].abs()).max(sides[0][1].abs() + sides[1][1].abs());
            let (index, ..) = cell_at(words, at, reach);
            let sorted = |words: &[u32]| {
                let mut all: Vec<u32> = listed(words, index).iter().map(|n| n & 0xffff).collect();
                all.sort_unstable();
                all
            };
            assert_eq!(sorted(words), sorted(&built));
            let count = words[words[1] as usize + index * CELL_WORDS + 1];
            let (day, night, all) = (walked(count, reach, false), walked(count, reach, true), listed(words, index));
            assert!(day <= night && night <= all.len());
            for (k, &reference) in all.iter().enumerate() {
                let band = !meets(words, count, reference, at, sides, metres);
                read += usize::from(k < day && !band);
                missed += usize::from(k < day && band);
                if k < day && !band {
                    continue;
                }
                let s = &words[words[3] as usize + (reference & 0xffff) as usize * SEGMENT_WORDS..][..SEGMENT_WORDS];
                assert!(k < night || s[7] >> 31 == 0, "a lit segment is left out by night");
                let f = |n: usize| f32::from_bits(s[n]);
                let (d, e) = ([(at[0] - f(0)) * metres[0], (at[1] - f(1)) * metres[1]], [(f(2) - f(0)) * metres[0], (f(3) - f(1)) * metres[1]]);
                let t = ((d[0] * e[0] + d[1] * e[1]) / (e[0] * e[0] + e[1] * e[1])).clamp(0.0, 1.0);
                let off = [d[0] - e[0] * t, d[1] - e[1] * t];
                let distance = off[0].hypot(off[1]);
                let footprint: f32 = sides.iter().map(|v| ((v[0] * metres[0] * off[0] + v[1] * metres[1] * off[1]) / distance).abs()).sum();
                assert!(distance >= f(4) + 0.5 * footprint, "{at:?} {sides:?}: {distance} m");
                left_out += 1;
                lit += (s[7] >> 31) as usize;
            }
        }
        assert!(left_out > 1000 && lit > 100, "{left_out} {lit}");
        println!("by day {read} segments are read and {missed} are not");
        assert!(missed > read, "the bands leave out {missed} segments, and {read} are read");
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
        tile.glow = Some(vec![[glow_byte(4.0, 0), glow_byte(1.0, 1), glow_byte(0.5, 2), glow_byte(0.25, 3)]; GLOW * GLOW]);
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
        for level in [0, 6] {
            let side = GLOW >> level;
            let before = (GLOW * GLOW * 4 - side * side * 4) / 3;
            let word = table.words[table.words[GLOW_WORD] as usize + before];
            assert!((glow_value((word >> 24) as u8, 3) - 0.25).abs() < 0.02);
        }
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

    /// A carriageway of a motorway, three lanes east, on a route; and
    /// one of two lanes west beside it on another route.
    fn carriageways() -> (RoadTile, [u8; 2]) {
        use crate::tile::Route;
        let volumes = [crate::traffic::volume_byte(crate::traffic::volume(Class::Motorway, true).unwrap()); 2];
        let mut east = line(Class::Motorway, 16.5, &[[-100, 5461], [16500, 5461]]);
        east.min_level = 7;
        east.lanes = 3;
        east.one_way = true;
        // Distances along the route at its two points: 16,600 lattice
        // steps of 0.15 m and a little, rounded as the tile holds them.
        east.route = Some(Route { key: 0xfeed, speed: 21, volume: volumes[0], along: vec![0, crate::tile::route_units(13, 2540.0)] });
        let mut west = line(Class::Motorway, 12.8, &[[16500, 5900], [-100, 5900]]);
        west.min_level = 7;
        west.lanes = 2;
        west.one_way = true;
        west.chain = 8;
        west.route = Some(Route { key: 0xbeef, speed: 24, volume: volumes[1], along: vec![0, crate::tile::route_units(13, 2540.0)] });
        (tile(vec![east, west]), volumes)
    }

    /// The near lanes' mean (roads.wgsl, `road_traffic`): a lane holds
    /// `traffic::density` vehicles a slot, so `density ÷ SLOT` a metre.
    /// The far field holds as many over its cells, at an hour share of
    /// 1; and their way.
    #[test]
    fn the_far_fields_vehicles_are_the_near_lanes_mean() {
        use crate::traffic::{SLOT, density, lane_class, speed};
        let (tile, volumes) = carriageways();
        let metres = metres(&tile);
        let mut table = build(&tile);
        add_vehicles(&mut table.words, tile.id);
        let hour = 0.07;
        // Vehicles a metre of each carriageway, by its lanes from the
        // median.
        let per_metre = |volume: u8, route: u32, lanes: u32| -> f64 {
            (0..lanes).map(|lane| density(volume, lane_class(route, lane), hour) as f64 / SLOT / hour as f64).sum()
        };
        let (east, west) = (per_metre(volumes[0], 21, 3), per_metre(volumes[1], 24, 2));
        assert!(east > 0.0 && west > 0.0);
        let cell = SIDE / FAR as f32;
        let (width, area) = ((cell * metres[0]) as f64, (cell * metres[0] * cell * metres[1]) as f64);
        // A fine cell on the eastbound carriageway only: 5,461 of 16,384
        // is row 21; and one with both, row 22 holding 5,900.
        let row = |lattice: f32| (lattice * SIDE / UNITS as f32 / cell) as usize;
        assert_ne!(row(5461.0), row(5900.0));
        for (r, expected, way) in [(row(5461.0), east, east), (row(5900.0), west, -west)] {
            let held = far_vehicles_at(&table.words, 0, 30, r).unwrap();
            let groups = held.groups;
            let near = expected * width / area;
            let vehicles = groups[3] as f64 / HECTARE as f64;
            assert!((vehicles - near).abs() < 2e-3 * near, "row {r}: {vehicles} {near}");
            assert_eq!(groups[..3], [0.0; 3], "a motorway is in the last group of fading at level 13");
            // All one way: along the axis, east, or against it.
            assert!(((held.way * held.axis[0]) as f64 - way / expected).abs() < 1e-3, "{held:?}");
        }
        // The whole tile, in the coarsest cell: every vehicle of both,
        // over the tile's area.
        let whole = far_vehicles_at(&table.words, 6, 0, 0).unwrap();
        let side = [(SIDE * metres[0]) as f64, (SIDE * metres[1]) as f64];
        let expected = (east + west) * side[0] / (side[0] * side[1]);
        assert!((whole.groups[3] as f64 / HECTARE as f64 - expected).abs() < 2e-3 * expected, "{whole:?} {expected}");
        // The mean way, to a 127th: more east than west.
        assert!(((whole.way * whole.axis[0]) as f64 - (east - west) / (east + west)).abs() < 1.0 / 127.0, "{whole:?}");
        // A table without routes has none.
        let mut crossing = build(&crossing());
        add_vehicles(&mut crossing.words, tile.id);
        assert_eq!(far_vehicles_at(&crossing.words, 0, 0, 0), None);
        // The tile's reader adds them, once it has put the near segments first.
        near_first(&mut table.words, tile.id);
        assert_eq!(crate::tile::RoadTile::cells(&tile.encode()).unwrap().1, table.words);
        let _ = speed(0);
    }

    /// A cell of one carriageway puts its vehicles on that carriageway:
    /// the strip runs along it, through its middle, as wide as its
    /// pavement and as long as the cell. A cell of both is as wide as
    /// their spread.
    #[test]
    fn the_far_fields_vehicles_lie_on_their_road() {
        let (tile, _) = carriageways();
        let metres = metres(&tile);
        let mut table = build(&tile);
        add_vehicles(&mut table.words, tile.id);
        let cell = SIDE / FAR as f32;
        let size = [cell * metres[0], cell * metres[1]];
        let row = (5461.0 * SIDE / UNITS as f32 / cell) as usize;
        // To the bytes' steps: the middle to a 254th of the cell, the
        // axis to 0.09°, the length and width to 2.2 %.
        let held = far_vehicles_at(&table.words, 0, 30, row).unwrap();
        let ([x, y], [east, north]) = (held.middle, held.axis);
        let middle = (row as f32 + 0.5) * size[1];
        let road = 5461.0 * SIDE / UNITS as f32 * metres[1];
        assert!(x.abs() <= 1.0 / 254.0, "{x}");
        assert!((middle + y * size[1] - road).abs() <= size[1] / 254.0, "{} {road}", middle + y * size[1]);
        assert!(east.abs() > 0.99999 && north.abs() < 0.0008, "{east} {north}");
        assert!((held.length * size[1] - size[0]).abs() < 0.023 * size[0], "{} {}", held.length * size[1], size[0]);
        assert!((held.width * size[1] - 16.5).abs() < 0.023 * 16.5, "{}", held.width * size[1]);
        // Both carriageways, D = 439 lattice steps apart, in the
        // coarsest cell: shares p and 1 - p of the vehicles have a
        // variance across of p(1 - p)D², so a strip √(12p(1 - p)) D
        // wide, between D and √3 D.
        let whole = far_vehicles_at(&table.words, 6, 0, 0).unwrap();
        let apart = 439.0 * SIDE / UNITS as f32 * metres[1];
        let width = whole.width * cell * 64.0 * metres[1];
        assert!(whole.axis[0].abs() > 0.9999);
        assert!(width > apart && width < 3f32.sqrt() * apart + 5.0, "{width} {apart}");
        // A cell without vehicles has none; the cells south and west of
        // one say that their block has some.
        let none = far_vehicles_at(&table.words, 0, 0, 0).unwrap();
        assert_eq!(none.groups, [0.0; 4]);
        assert!(!none.block);
        assert!(far_vehicles_at(&table.words, 0, 29, row - 1).unwrap().block);
        assert!(far_vehicles_at(&table.words, 0, 30, row).unwrap().block);
        assert!(!far_vehicles_at(&table.words, 0, 30, row + 3).unwrap().block);
    }

    /// The far field as the shader reads a cell (`road_far_vehicles`):
    /// the lamps its vehicles show an eye near the horizon whose view
    /// is `view`, flat, a unit vector, a vehicle each.
    fn far_shown(held: &FarVehicles, view: [f64; 2]) -> [f64; 2] {
        use crate::traffic::{LAMP_ANGLES, LAMP_ROWS, LAMP_STEP, lamp_table, spread, spread_way};
        static TABLE: std::sync::OnceLock<Vec<[f32; 4]>> = std::sync::OnceLock::new();
        let table = TABLE.get_or_init(lamp_table);
        let row = (held.aligned as f64 * (LAMP_ROWS - 1) as f64).round() as usize;
        let at = |degrees: f64| -> [f64; 2] {
            let x = degrees / LAMP_STEP;
            let n = (x as usize).min(LAMP_ANGLES - 2);
            let f = x - n as f64;
            let (a, b) = (table[row * LAMP_ANGLES + n], table[row * LAMP_ANGLES + n + 1]);
            [0, 1].map(|k| a[k] as f64 + (b[k] as f64 - a[k] as f64) * f)
        };
        let way = spread_way(spread(row as f64 / (LAMP_ROWS - 1) as f64));
        let along = 0.5 + 0.5 * (held.way as f64 / way).clamp(-1.0, 1.0);
        let c = (held.axis[0] as f64 * view[0] + held.axis[1] as f64 * view[1]).clamp(-1.0, 1.0);
        let degrees = c.acos().to_degrees();
        let (with, against) = (at(degrees), at(180.0 - degrees));
        [0, 1].map(|n| along * with[n] + (1.0 - along) * against[n])
    }

    /// A wide road of many lanes, a road across it and one aslant: the
    /// far field holds every vehicle of each, and shows an eye the lamps
    /// that their lanes show, for a fine cell of one road at any view,
    /// along it, aslant or across it at a grazing angle. A cell of the
    /// three takes their ways' spread.
    #[test]
    fn the_far_fields_lamps_are_the_lanes_lamps() {
        use crate::tile::Route;
        use crate::traffic::{SLOT, Side, density, lane_class, lanes};
        let volume = crate::traffic::volume_byte(crate::traffic::volume(Class::Motorway, true).unwrap());
        let route = |key: u32, speed: u8, steps: f64| Some(Route { key, speed, volume, along: vec![0, crate::tile::route_units(13, 2540.0 * steps / 16600.0)] });
        // A toll plaza's width: 12 lanes, 6 each way, 60 m.
        let mut plaza = line(Class::Motorway, 60.0, &[[-100, 3000], [16500, 3000]]);
        plaza.lanes = 12;
        plaza.route = route(0xa, 21, 16600.0);
        let mut across = line(Class::Primary, 12.0, &[[8000, -100], [8000, 16500]]);
        across.lanes = 4;
        across.chain = 8;
        across.route = route(0xb, 24, 16600.0);
        let mut aslant = line(Class::Trunk, 14.0, &[[200, 200], [16000, 12000]]);
        aslant.lanes = 3;
        aslant.chain = 9;
        aslant.route = route(0xc, 22, 19720.0);
        let tile = tile(vec![plaza.clone(), across.clone(), aslant.clone()]);
        let metres = metres(&tile);
        let mut table = build(&tile);
        add_vehicles(&mut table.words, tile.id);
        let hour = 0.07;
        // Each road's lanes, vehicles a metre, with their ways east and
        // north; and the road's length in the tile, m.
        let to_metres = |steps: [f32; 2]| [steps[0] * SIDE / UNITS as f32 * metres[0], steps[1] * SIDE / UNITS as f32 * metres[1]];
        let roads: Vec<(Vec<(f64, [f64; 2])>, f64)> = [(&plaza, 21, [16384.0, 0.0]), (&across, 24, [0.0, 16384.0]), (&aslant, 22, [15800.0, 11800.0])]
            .iter()
            .map(|(road, speed, span)| {
                let e = to_metres(*span);
                let length = e[0].hypot(e[1]) as f64;
                let tangent = [e[0] as f64 / length, e[1] as f64 / length];
                let lanes = lanes(road.lanes.into(), false, 0.5 * road.width, [0.0; 2], Side::Right)
                    .iter()
                    .map(|lane| (density(volume, lane_class(*speed, lane.lane), hour) as f64 / SLOT / hour as f64, tangent.map(|t| t * lane.travel as f64)))
                    .collect();
                (lanes, length)
            })
            .collect();
        // The fine cell on the plaza alone: its vehicles and the lamps
        // they show, at views along it, aslant and across, to a byte's
        // step.
        let cell = SIDE / FAR as f32;
        let size = to_metres([cell * UNITS as f32 / SIDE, cell * UNITS as f32 / SIDE]);
        let row = (3000.0 * SIDE / UNITS as f32 / cell) as usize;
        let held = far_vehicles_at(&table.words, 0, 4, row).unwrap();
        let per_metre: f64 = roads[0].0.iter().map(|l| l.0).sum();
        let expected = per_metre * size[0] as f64 / (size[0] * size[1]) as f64;
        let total: f64 = held.groups.iter().map(|&g| g as f64).sum::<f64>() / HECTARE as f64;
        assert!((total - expected).abs() < 2e-3 * expected, "{total} {expected}");
        assert!(held.aligned > 0.99, "{held:?}");
        for degrees in [0.0f64, 3.0, 6.0, 15.0, 45.0, 80.0, 88.0, 90.0, 92.0, 135.0, 177.0, 180.0] {
            let view = [degrees.to_radians().cos(), degrees.to_radians().sin()];
            let lanes = roads[0].0.iter().fold([0.0; 2], |sum, (n, way)| {
                let s = crate::traffic::lamps_low((way[0] * view[0] + way[1] * view[1]).clamp(-1.0, 1.0).acos().to_degrees());
                [sum[0] + n * s[0] / per_metre, sum[1] + n * s[1] / per_metre]
            });
            let far = far_shown(&held, view);
            for k in 0..2 {
                assert!((far[k] - lanes[k]).abs() <= 0.02 * lanes[k] + 2e-4, "{degrees}°: far {far:?}, lanes {lanes:?}");
            }
        }
        // The coarsest cell holds every vehicle of the three.
        let whole = far_vehicles_at(&table.words, 6, 0, 0).unwrap();
        let side = to_metres([UNITS as f32, UNITS as f32]);
        let all: f64 = roads.iter().map(|(lanes, length)| lanes.iter().map(|l| l.0).sum::<f64>() * length).sum();
        let expected = all / (side[0] * side[1]) as f64;
        let total: f64 = whole.groups.iter().map(|&g| g as f64).sum::<f64>() / HECTARE as f64;
        assert!((total - expected).abs() < 2e-3 * expected, "{total} {expected}");
        // How closely their axes keep together: the length of the mean
        // of their doubled angles' unit vectors, to a 15th.
        let mut doubled = [0.0; 2];
        for (lanes, length) in &roads {
            for (n, way) in lanes {
                doubled[0] += n * length * (way[0] * way[0] - way[1] * way[1]) / all;
                doubled[1] += n * length * 2.0 * way[0] * way[1] / all;
            }
        }
        let aligned = doubled[0].hypot(doubled[1]);
        assert!(aligned > 0.05 && aligned < 0.95, "{aligned}");
        assert!((whole.aligned as f64 - aligned).abs() <= 0.51 / 15.0, "{} {aligned}", whole.aligned);
    }

    /// A route that widens to a toll plaza carries the same vehicles
    /// through it: its plaza's lanes share its usual lanes' volume.
    #[test]
    fn a_wider_route_shares_its_vehicles() {
        use crate::tile::Route;
        let volume = crate::traffic::volume_byte(crate::traffic::volume(Class::Motorway, true).unwrap());
        let route = |along: Vec<i64>| Some(Route { key: 0x7011, speed: 21, volume, along });
        let units = |steps: f64| crate::tile::route_units(13, 2540.0 * steps / 16600.0);
        // Four lanes one way for 14,000 lattice steps, then twelve for
        // 2,000.
        let mut road = line(Class::Motorway, 16.0, &[[-100, 4000], [14000, 4000]]);
        road.lanes = 4;
        road.one_way = true;
        road.route = route(vec![0, units(14100.0)]);
        let mut plaza = line(Class::Motorway, 48.0, &[[14000, 4000], [16500, 4000]]);
        plaza.lanes = 12;
        plaza.one_way = true;
        plaza.chain = 8;
        plaza.route = route(vec![units(14100.0), units(16600.0)]);
        let tile = tile(vec![road, plaza]);
        let mut table = build(&tile);
        add_vehicles(&mut table.words, tile.id);
        let cell = SIDE / FAR as f32;
        let row = (4000.0 * SIDE / UNITS as f32 / cell) as usize;
        let (narrow, wide) = (far_vehicles_at(&table.words, 0, 20, row).unwrap(), far_vehicles_at(&table.words, 0, 60, row).unwrap());
        let total = |v: &FarVehicles| v.groups.iter().sum::<f32>();
        // The same flow; the third lane and those beyond are slower, so
        // as dense as their speeds give (`traffic::lane_class`).
        let slowness = |lanes: u32| (0..lanes).map(|l| 1.0 / crate::traffic::speed(crate::traffic::lane_class(21, l))).sum::<f64>() / lanes as f64;
        let expected = slowness(12) / slowness(4);
        assert!((total(&wide) as f64 / total(&narrow) as f64 - expected).abs() < 0.01, "{} {} {expected}", total(&wide), total(&narrow));
        let routes_at = table.words[ROUTES_WORD] as usize;
        let shares: Vec<f64> = (0..2).map(|n| lane_share(table.words[routes_at + n * ROUTE_WORDS + 3])).collect();
        assert!(shares.contains(&1.0) && shares.iter().any(|&s| (s - 4.0 / 12.0).abs() < 1.0 / 255.0), "{shares:?}");
    }

    /// A ramp that turns through a quarter circle inside one cell: its
    /// ways spread evenly over 90 degrees, and the far field shows the
    /// eye the lamps its lanes show, at any view, to a fifth of the
    /// brightest: its row is a 15th of `aligned` off, 2.5 degrees of
    /// spread each side (`FarVehicles::aligned`).
    #[test]
    fn the_far_fields_lamps_follow_a_curve() {
        use crate::tile::Route;
        use crate::traffic::lamps_low;
        let volume = crate::traffic::volume_byte(crate::traffic::volume(Class::Motorway, true).unwrap());
        // A level-3 cell is 2,048 lattice steps a side; the ramp turns
        // about its middle, 784 steps north (120 m) out, a circle in
        // metres.
        let square = metres(&tile(Vec::new()));
        let points: Vec<[i32; 2]> = (0..=24)
            .map(|k| {
                let a = k as f64 / 24.0 * std::f64::consts::FRAC_PI_2;
                [(5120.0 + 784.0 * (square[1] / square[0]) as f64 * a.cos()).round() as i32, (5120.0 + 784.0 * a.sin()).round() as i32]
            })
            .collect();
        let mut ramp = line(Class::Motorway, 5.0, &points);
        ramp.lanes = 1;
        ramp.one_way = true;
        ramp.route = Some(Route { key: 0xd, speed: 20, volume, along: vec![0; points.len()].iter().enumerate().map(|(k, _)| crate::tile::route_units(13, 190.0 * k as f64 / 24.0)).collect() });
        let tile = tile(vec![ramp]);
        let metres = metres(&tile);
        let mut table = build(&tile);
        add_vehicles(&mut table.words, tile.id);
        let held = far_vehicles_at(&table.words, 3, 2, 2).unwrap();
        // The lanes: each piece's way, weighted by its length.
        let to_metres = |p: [i32; 2]| [p[0] as f64 * (SIDE / UNITS as f32 * metres[0]) as f64, p[1] as f64 * (SIDE / UNITS as f32 * metres[1]) as f64];
        let pieces: Vec<([f64; 2], f64)> = points
            .windows(2)
            .map(|w| {
                let (a, b) = (to_metres(w[0]), to_metres(w[1]));
                let e = [b[0] - a[0], b[1] - a[1]];
                let length = e[0].hypot(e[1]);
                ([e[0] / length, e[1] / length], length)
            })
            .collect();
        let all: f64 = pieces.iter().map(|p| p.1).sum();
        let mut brightest = [0.0f64; 2];
        let mut worst = [0.0f64; 2];
        for degrees in (0..360).step_by(3) {
            let r = (degrees as f64).to_radians();
            let view = [r.cos(), r.sin()];
            let lanes = pieces.iter().fold([0.0; 2], |sum, (way, length)| {
                let s = lamps_low((way[0] * view[0] + way[1] * view[1]).clamp(-1.0, 1.0).acos().to_degrees());
                [sum[0] + s[0] * length / all, sum[1] + s[1] * length / all]
            });
            let far = far_shown(&held, view);
            for k in 0..2 {
                brightest[k] = brightest[k].max(lanes[k]);
                worst[k] = worst[k].max((far[k] - lanes[k]).abs());
            }
        }
        for k in 0..2 {
            assert!(worst[k] < 0.2 * brightest[k], "{k}: off by {} of {}; {held:?}", worst[k], brightest[k]);
        }
    }

    /// The far field's vehicles are linear in the hour share, as the
    /// shader takes them, only where no lane reaches its capacity or a
    /// vehicle a slot: so no class's volume may, in the busiest hour, at
    /// the slowest speed a lane of a route of 25 mph has.
    #[test]
    fn no_lane_reaches_its_capacity() {
        use crate::traffic::{CAPACITY, HOURS, SLOT, lane_class, speed, speed_class, volume};
        let busiest = HOURS.iter().copied().fold(0.0, f32::max) as f64;
        let slowest = speed(lane_class(speed_class(25.0 * 0.447_04), 2));
        for class in [Class::Motorway, Class::Trunk, Class::Primary, Class::Ramp, Class::Link] {
            for urban in [false, true] {
                let hourly = volume(class, urban).unwrap() * busiest;
                assert!(hourly < CAPACITY, "{class:?} {hourly}");
                assert!(hourly / 3600.0 / slowest * SLOT < 1.0, "{class:?}");
            }
        }
    }

    #[test]
    fn halves_round_to_the_nearest() {
        for v in [0.0f32, 1.0, -2.5, 0.1, 1e-6, 6.1e-5, 1234.5, 65504.0, 3.3e-3] {
            let back = f16_value(f16_bits(v));
            assert!((back - v).abs() <= v.abs() * 2f32.powi(-11) + 2f32.powi(-25), "{v} {back}");
        }
        assert_eq!(f16_bits(1.0), 0x3c00);
        assert_eq!(f16_bits(-2.0), 0xc000);
        assert_eq!(f16_bits(1e9), 0x7bff);
        assert_eq!(f16_bits(65504.0), 0x7bff);
        assert_eq!(f16_bits(2f32.powi(-24)), 1);
    }

}
