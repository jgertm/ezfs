//! A tile of roads: every line that comes within reach of one tile of
//! the quadtree, at that tile's level of detail. An airport's pavement
//! and paint are not here: they are meshes of its landmark
//! (`landmark_paving`).
//!
//! # Coordinates
//!
//! A point is two whole numbers on a lattice of `UNITS` steps to the
//! tile's side, counted east and north from the tile's south-west
//! corner. The lattice of level `L + 1` is that of level `L` halved,
//! and all tiles of a level share one lattice, so a point two tiles
//! hold has the same place in both. At level 13 a step is 0.15 m.
//! Lines run on past the tile's edges as far as they matter to it;
//! such points lie below 0 or above `UNITS`.
//!
//! # The file
//!
//! | bytes | content                                  |
//! |-------|------------------------------------------|
//! | 4     | magic, "FSRD"                            |
//! | 1     | format version                           |
//! | 1     | level                                    |
//! | 1     | the jurisdiction whose rules made it: 0 the United States, 1 California (`Jurisdiction`) |
//! | 1     | zero                                     |
//! | 4     | x, little endian                         |
//! | 4     | y, little endian                         |
//! | 4     | length of the body, inflated             |
//! | 4     | length of the body, deflated             |
//! | 4     | words of the table of cells              |
//! | 4     | length of the table of cells, deflated   |
//! | ..    | the body, deflated                       |
//! | rest  | the table of cells, deflated             |
//!
//! The table of cells is what the shader reads (`grid`): a function of
//! the body alone, worked out when the tile is written, because it
//! takes a browser a third of a second a tile to work out, and a scene
//! has a dozen tiles. Each field's nonzero byte planes are grouped
//! before deflating (see `packing` for the layout). Version 7 is
//! version 6 with the routes.
//!
//! The body is two lists; whole numbers are LEB128 varints, signed
//! ones zigzagged first. First the number of descriptions and each
//! description, which many lines share:
//!
//! | size   | content                                                    |
//! |--------|------------------------------------------------------------|
//! | 1      | class (`Class`)                                            |
//! | 1      | surface (`Surface`)                                        |
//! | 1      | style of paint (`Style`)                                   |
//! | 1      | lanes in all                                               |
//! | 1      | flags: 1 one way; 2, 4, 8 the width, the lanes, the surface were tagged; 16 lit by street lights (`lighting`) |
//! | 1      | the coarsest level the line is in (`rules::min_level`)     |
//! | 1, 1   | shoulders left and right, units of 0.05 m                  |
//! | varint | width, shoulders included, units of 0.05 m                 |
//!
//! Then the number of routes and each route, in the order the lines
//! first name them:
//!
//! | size   | content                                                    |
//! |--------|------------------------------------------------------------|
//! | 4      | the route's key, little endian                             |
//! | 1      | its class of speed (`traffic::speed`)                      |
//! | 1      | its vehicles a lane a day, as `traffic::volume_byte`       |
//!
//! Then the number of lines and each line:
//!
//! | size   | content                                                    |
//! |--------|------------------------------------------------------------|
//! | varint | which description                                          |
//! | varint | chain                                                      |
//! | varint | distance along the way at the line's first point, 0.1 m    |
//! | varint | number of points                                           |
//! | varints| each point's east and north, as differences from the point before; the first from the last point of the line before, or from 0, 0 |
//! | varint | 0 if the line is on no route; else 1 + 4 × its route's number + 1 if its distance falls along its points + 2 if it begins where a line before it on the route begins or ends, with the distance there (`Route`) |
//!
//! A line on a route then has:
//!
//! | size   | content                                                    |
//! |--------|------------------------------------------------------------|
//! | varint | unless it begins where a line before it does: the distance along the route at the first point, in steps of the level's (`route_shift`), zigzagged |
//! | varints| at each other point, the distance along the route less that at the point before, less the length from that point (`chord`), or plus it where the distance falls; in steps, zigzagged |
//!
//! The light of the land under the tile is not in the body: it is in
//! the table of cells (`grid::GLOW_WORD`), which `decode` reads it back
//! from, so that a tile carries it once.
//!
//! `chain` is the same number for ways that run on into each other
//! (`paver`), numbered within the tile: the shader lets a road's paint
//! stop where another chain crosses it, and not where one way of a
//! road ends and the next begins. The distance along the way is what
//! keeps a broken line's stripes in step from tile to tile.
//!
//! A route (`paver`'s routes) is a road followed through its
//! junctions, with traffic on it (`traffic`). Its key and its distances
//! are the same in every tile and at every level: a distance belongs to
//! a point of the way, measured along the way's whole geometry, not
//! along a level's simplified line. So a vehicle keeps its place across
//! a tile's edge and from one level to the next.
//!
//! A tile is a database derived from OpenStreetMap, under the Open
//! Database License; `ATTRIBUTION` is its notice. README, Roads.

use terrain::TileId;

use crate::class::{Class, Surface};
use crate::rules::{Jurisdiction, Style};

const MAGIC: &[u8; 4] = b"FSRD";
const VERSION: u8 = 9;

/// Cells along a side of a tile's grid of the land's light.
pub const GLOW: usize = 64;

/// The most each byte of the land's light holds: illuminance, lx, and
/// exitance, lm/m². A byte is the square root of its share of that, so
/// that dim land keeps its precision.
pub const GLOW_MOST: [f32; 2] = [32.0, 8.0];

/// A value of the land's light as a byte.
/// Channels 2 and 3 hold the buildings' and residential shares of the
/// other light, in the other light's unit.
pub fn glow_byte(value: f32, channel: usize) -> u8 {
    ((value / GLOW_MOST[channel.min(1)]).clamp(0.0, 1.0).sqrt() * 255.0).round() as u8
}

/// A byte of the land's light as its value.
pub fn glow_value(byte: u8, channel: usize) -> f32 {
    let share = byte as f32 / 255.0;
    share * share * GLOW_MOST[channel.min(1)]
}
const HEADER: usize = 32;

/// Lattice steps along a tile's side.
pub const UNITS: i32 = 16384;

pub use road_design::dimensions::{Basis, metres_per_degree, spacing};

/// A piece of a way.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Line {
    pub class: Class,
    pub surface: Surface,
    pub style: Style,
    pub lanes: u8,
    pub one_way: bool,
    pub basis: Basis,
    pub min_level: u8,
    /// The paved width and, of it, the shoulders left and right, m.
    pub width: f32,
    pub shoulders: [f32; 2],
    pub chain: u32,
    /// Whether it is lit by street lights: it runs through built-up
    /// land and its class is lit (`lighting`).
    pub lit: bool,
    /// Distance along the way at the first point, m.
    pub start: f32,
    /// East and north on the tile's lattice.
    pub points: Vec<[i32; 2]>,
    /// The route it is on, if its class has traffic.
    pub route: Option<Route>,
}

/// A line's place on a route (`traffic`).
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Route {
    /// The route's key: the same in every tile and level.
    pub key: u32,
    /// Its class of speed (`traffic::speed`) and its vehicles a lane a
    /// day (`traffic::volume_byte`).
    pub speed: u8,
    pub volume: u8,
    /// The distance along the route at each of the line's points, units
    /// of `ROUTE_UNIT`.
    pub along: Vec<i64>,
}

/// The units of a distance along a route, to a metre.
pub const ROUTE_UNIT: f64 = 256.0;

/// log2 of the step a level's tiles round a route's distances to, in
/// units of `ROUTE_UNIT`: the power of two nearest under a quarter of
/// the level's `tolerance`. A vehicle is then as far from its place as
/// a line is from its way, a sixteenth of a pixel where the level is
/// drawn; 1/8 m at level 13, 8 m at level 7. Every tile of a level
/// rounds a point's distance alike, so a vehicle keeps its place across
/// a tile's edge.
pub fn route_shift(level: u8) -> u32 {
    (tolerance(level) / 4.0 * ROUTE_UNIT).log2().floor().max(0.0) as u32
}

/// A distance along a route, m, as a level's tiles hold it: units of
/// `ROUTE_UNIT`, rounded to the level's step.
pub fn route_units(level: u8, metres: f64) -> i64 {
    let step = (1i64 << route_shift(level)) as f64;
    ((metres * ROUTE_UNIT / step).round() * step) as i64
}

impl RoadTile {
    /// The length from one point of the tile's lattice to another, units
    /// of `ROUTE_UNIT`, on the scale of the tile's middle: what a route's
    /// distance grows by between them, near enough that the file keeps
    /// only the difference.
    /// In steps of the level's (`route_shift`).
    pub fn chord(&self, a: [i32; 2], b: [i32; 2]) -> i64 {
        let metres = self.metres(self.id.south() + self.id.size() / 2.0);
        let step = (1i64 << route_shift(self.id.level)) as f64;
        (((b[0] - a[0]) as f64 * metres[0]).hypot((b[1] - a[1]) as f64 * metres[1]) * ROUTE_UNIT / step).round() as i64
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RoadTile {
    pub id: TileId,
    /// Whose rules its numbers are by: what lights it and how.
    pub jurisdiction: Jurisdiction,
    pub lines: Vec<Line>,
    /// The light of the land under it: for each of `GLOW` by `GLOW`
    /// cells, rows from the south, the bytes of `glow_byte`: the street
    /// lights', the other light's, and of that the share the buildings
    /// send out of their windows, and the residential share. None where
    /// the land sends up no light.
    pub glow: Option<Vec<[u8; 4]>>,
}

/// Degrees to a lattice step at a level.
pub fn step(level: u8) -> f64 {
    TileId::size_at(level) / UNITS as f64
}

/// A point's place on the lattice of a level, counted from the
/// antimeridian and the south pole: east, north.
pub fn lattice(level: u8, lat: f64, lon: f64) -> [i64; 2] {
    let step = step(level);
    [((lon + 180.0) / step).round() as i64, ((lat + 90.0) / step).round() as i64]
}

/// How far a line of a level's tiles may stray from its way, m: a
/// sixteenth of the level's sample spacing, which is a quarter of the
/// smallest pixel its tiles are drawn with, and never under a
/// decimetre.
pub fn tolerance(level: u8) -> f64 {
    (spacing(level) / 16.0).max(0.1)
}

impl RoadTile {
    /// A tile with nothing in it.
    pub fn empty(id: TileId) -> RoadTile {
        RoadTile { id, jurisdiction: Jurisdiction::Us, lines: Vec::new(), glow: None }
    }

    /// The lattice coordinates of the tile's south-west corner.
    pub fn corner(id: TileId) -> [i64; 2] {
        [id.x as i64 * UNITS as i64, id.y as i64 * UNITS as i64]
    }

    /// Latitude and longitude of a point of the tile's lattice, degrees.
    pub fn position(&self, point: [i32; 2]) -> (f64, f64) {
        let step = step(self.id.level);
        (self.id.south() + point[1] as f64 * step, self.id.west() + point[0] as f64 * step)
    }

    /// A latitude and longitude on the tile's lattice, not rounded.
    pub fn place(&self, lat: f64, lon: f64) -> [f64; 2] {
        let step = step(self.id.level);
        [(lon - self.id.west()) / step, (lat - self.id.south()) / step]
    }

    /// Metres to a lattice step, east and north, at a latitude.
    pub fn metres(&self, lat: f64) -> [f64; 2] {
        let step = step(self.id.level);
        metres_per_degree(lat).map(|m| m * step)
    }

    /// The lines whose pavement a point is on, each with how far the
    /// point is from its middle, m: to the right of it positive.
    pub fn at(&self, lat: f64, lon: f64) -> Vec<(&Line, f64)> {
        self.near(lat, lon, 0.0)
    }

    /// The lines whose pavement comes within `margin` metres of a point.
    pub fn near(&self, lat: f64, lon: f64, margin: f64) -> Vec<(&Line, f64)> {
        self.near_within(&self.bounds(), lat, lon, margin)
    }

    /// For each line, the least and the greatest east and north of its
    /// points: what `near_within` leaves most lines out by. A coarse
    /// tile holds tens of thousands of lines, and one asked of many
    /// points works these out once.
    pub fn bounds(&self) -> Vec<[i32; 4]> {
        self.lines
            .iter()
            .map(|line| {
                line.points.iter().fold([i32::MAX, i32::MAX, i32::MIN, i32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
            })
            .collect()
    }

    /// `near`, with the tile's `bounds`: the same lines, found without
    /// measuring to those whose bounds are further than their reach.
    pub fn near_within(&self, bounds: &[[i32; 4]], lat: f64, lon: f64, margin: f64) -> Vec<(&Line, f64)> {
        let metres = self.metres(lat);
        let p = self.place(lat, lon);
        let mut found = Vec::new();
        for (line, b) in self.lines.iter().zip(bounds) {
            let reach = line.width as f64 / 2.0 + margin;
            let east = (b[0] as f64 - p[0]).max(p[0] - b[2] as f64) * metres[0];
            let north = (b[1] as f64 - p[1]).max(p[1] - b[3] as f64) * metres[1];
            if east > reach || north > reach {
                continue;
            }
            let offset = line
                .points
                .windows(2)
                .map(|pair| {
                    let a = [(pair[0][0] as f64 - p[0]) * metres[0], (pair[0][1] as f64 - p[1]) * metres[1]];
                    let b = [(pair[1][0] as f64 - p[0]) * metres[0], (pair[1][1] as f64 - p[1]) * metres[1]];
                    let e = [b[0] - a[0], b[1] - a[1]];
                    let along = (-(a[0] * e[0] + a[1] * e[1]) / (e[0] * e[0] + e[1] * e[1]).max(1e-12)).clamp(0.0, 1.0);
                    let nearest = [a[0] + e[0] * along, a[1] + e[1] * along];
                    // The point is at the origin: right of the line
                    // where the line passes it anticlockwise.
                    let side = if e[0] * nearest[1] - e[1] * nearest[0] >= 0.0 { 1.0 } else { -1.0 };
                    side * nearest[0].hypot(nearest[1])
                })
                .min_by(|a: &f64, b: &f64| a.abs().total_cmp(&b.abs()));
            if let Some(offset) = offset.filter(|o| o.abs() <= line.width as f64 / 2.0 + margin) {
                found.push((line, offset));
            }
        }
        found
    }

    pub fn encode(&self) -> Vec<u8> {
        self.encode_with_table().0
    }

    /// `encode`, and the table as `cells` reads it from the file: for
    /// whoever writes tiles to hold it to what the shader can take.
    pub fn encode_with_table(&self) -> (Vec<u8>, crate::grid::Table) {
        let twentieth = |m: f32| (m * 20.0).round();
        let description = |line: &Line| {
            let flags = line.one_way as u8 | (line.basis.width as u8) << 1 | (line.basis.lanes as u8) << 2 | (line.basis.surface as u8) << 3 | (line.lit as u8) << 4;
            let mut bytes = vec![line.class as u8, line.surface as u8, line.style as u8, line.lanes, flags, line.min_level];
            bytes.extend(line.shoulders.map(|s| twentieth(s).clamp(0.0, 255.0) as u8));
            varint(&mut bytes, twentieth(line.width) as u64);
            bytes
        };
        // In the order they first appear.
        let mut descriptions: Vec<Vec<u8>> = Vec::new();
        let which: Vec<usize> = self
            .lines
            .iter()
            .map(|line| {
                let bytes = description(line);
                descriptions.iter().position(|known| *known == bytes).unwrap_or_else(|| {
                    descriptions.push(bytes);
                    descriptions.len() - 1
                })
            })
            .collect();
        let mut body = Vec::new();
        varint(&mut body, descriptions.len() as u64);
        body.extend(descriptions.iter().flatten());
        // The routes, in the order they first appear.
        let mut routes: Vec<(u32, u8, u8)> = Vec::new();
        for route in self.lines.iter().filter_map(|line| line.route.as_ref()) {
            if !routes.contains(&(route.key, route.speed, route.volume)) {
                routes.push((route.key, route.speed, route.volume));
            }
        }
        varint(&mut body, routes.len() as u64);
        for &(key, speed, volume) in &routes {
            body.extend(key.to_le_bytes());
            body.extend([speed, volume]);
        }
        // Where lines on each route begin and end, and the distance there.
        let mut ends: std::collections::HashMap<(usize, [i32; 2]), i64> = std::collections::HashMap::new();
        varint(&mut body, self.lines.len() as u64);
        let mut last = [0i32; 2];
        for (line, which) in self.lines.iter().zip(which) {
            varint(&mut body, which as u64);
            varint(&mut body, line.chain as u64);
            varint(&mut body, (line.start * 10.0).round() as u64);
            varint(&mut body, line.points.len() as u64);
            for point in &line.points {
                for axis in 0..2 {
                    varint(&mut body, zigzag(point[axis] as i64 - last[axis] as i64));
                }
                last = *point;
            }
            match &line.route {
                None => body.push(0),
                Some(route) => {
                    assert_eq!(route.along.len(), line.points.len(), "a route's distance at every point");
                    let falls = route.along.last() < route.along.first();
                    let number = routes.iter().position(|&r| r == (route.key, route.speed, route.volume)).expect("every route is listed");
                    let first = (number, line.points[0]);
                    let continues = ends.get(&first) == Some(&route.along[0]);
                    varint(&mut body, 1 + 4 * number as u64 + falls as u64 + 2 * continues as u64);
                    let shift = route_shift(self.id.level);
                    let steps = |units: i64| {
                        assert_eq!(units & ((1 << shift) - 1), 0, "a route's distances are rounded to the level's step");
                        units >> shift
                    };
                    if !continues {
                        varint(&mut body, zigzag(steps(route.along[0])));
                    }
                    ends.insert(first, route.along[0]);
                    ends.insert((number, *line.points.last().expect("a line has points")), *route.along.last().expect("a route has distances"));
                    for n in 1..route.along.len() {
                        let chord = self.chord(line.points[n - 1], line.points[n]);
                        let step = steps(route.along[n]) - steps(route.along[n - 1]);
                        varint(&mut body, zigzag(if falls { step + chord } else { step - chord }));
                    }
                }
            }
        }
        if let Some(glow) = &self.glow {
            assert_eq!(glow.len(), GLOW * GLOW, "a grid of the land's light is GLOW by GLOW");
        }
        let mut file = Vec::with_capacity(HEADER + body.len() / 2);
        file.extend(MAGIC);
        file.extend([VERSION, self.id.level, self.jurisdiction as u8, 0]);
        file.extend(self.id.x.to_le_bytes());
        file.extend(self.id.y.to_le_bytes());
        file.extend((body.len() as u32).to_le_bytes());
        let deflated = miniz_oxide::deflate::compress_to_vec(&body, 9);
        let mut table = crate::grid::build(self);
        let words = &table.words;
        file.extend((deflated.len() as u32).to_le_bytes());
        file.extend((words.len() as u32).to_le_bytes());
        let bytes = crate::packing::pack(words);
        let cells = miniz_oxide::deflate::compress_to_vec(&bytes, 9);
        file.extend((cells.len() as u32).to_le_bytes());
        file.extend(deflated);
        file.extend(cells);
        crate::grid::add_vehicles(&mut table.words, self.id);
        (file, table)
    }

    /// The header's fields: the tile, the body's length inflated and
    /// deflated, and the words of the table of cells.
    fn header(file: &[u8]) -> Result<(TileId, usize, usize, usize), String> {
        if file.len() < HEADER || &file[..4] != MAGIC {
            return Err("not a tile of roads".into());
        }
        if file[4] != VERSION {
            return Err(format!("unsupported format version {}", file[4]));
        }
        let word = |at: usize| u32::from_le_bytes([file[at], file[at + 1], file[at + 2], file[at + 3]]);
        let id = TileId { level: file[5], x: word(8), y: word(12) };
        let (length, deflated, words) = (word(16) as usize, word(20) as usize, word(24) as usize);
        if file.len() != HEADER + deflated + word(28) as usize {
            return Err("corrupt: not as long as the header says".into());
        }
        Ok((id, length, deflated, words))
    }

    /// Whose rules made the tile, without reading the rest of it.
    pub fn jurisdiction(file: &[u8]) -> Result<Jurisdiction, String> {
        RoadTile::header(file)?;
        Jurisdiction::from_u8(file[6]).ok_or(format!("unknown jurisdiction {}", file[6]))
    }

    /// The tile's table of cells, as the shader reads it, without the
    /// rest of the tile: what `grid::build` makes of the tile, with each
    /// cell's near segments first (`grid::near_first`) and the far field's
    /// vehicles (`grid::add_vehicles`).
    pub fn cells(file: &[u8]) -> Result<(TileId, Vec<u32>), String> {
        let (id, _, deflated, words) = RoadTile::header(file)?;
        let size = words.checked_mul(4).filter(|&size| size <= crate::grid::MOST_BYTES).ok_or("corrupt: shader table exceeds its budget")?;
        let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(&file[HEADER + deflated..], size + crate::packing::OVERHEAD)
            .map_err(|e| format!("inflating the cells: {e}"))?;
        let mut table = crate::packing::unpack(&bytes, words).ok_or("corrupt: invalid shader table columns")?;
        crate::grid::near_first(&mut table, id);
        crate::grid::add_vehicles(&mut table, id);
        Ok((id, table))
    }

    pub fn decode(file: &[u8]) -> Result<RoadTile, String> {
        let (id, length, deflated, _) = RoadTile::header(file)?;
        let jurisdiction = RoadTile::jurisdiction(file)?;
        let body = miniz_oxide::inflate::decompress_to_vec_with_limit(&file[HEADER..HEADER + deflated], length)
            .map_err(|e| format!("inflating: {e}"))?;
        if body.len() != length {
            return Err("corrupt: the body is not as long as the header says".into());
        }
        let mut read = Reader { bytes: &body, at: 0 };
        // A description as a line without a place.
        let count = read.varint()? as usize;
        let mut descriptions = Vec::with_capacity(count.min(1 << 16));
        for _ in 0..count {
            let [class, surface, style, lanes, flags, min_level, left, right] = read.take::<8>()?;
            descriptions.push(Line {
                class: Class::from_u8(class).ok_or(format!("unknown class {class}"))?,
                surface: Surface::from_u8(surface).ok_or(format!("unknown surface {surface}"))?,
                style: Style::from_u8(style).ok_or(format!("unknown style {style}"))?,
                lanes,
                one_way: flags & 1 != 0,
                basis: Basis { width: flags & 2 != 0, lanes: flags & 4 != 0, surface: flags & 8 != 0 },
                lit: flags & 16 != 0,
                min_level,
                width: read.varint()? as f32 / 20.0,
                shoulders: [left as f32 / 20.0, right as f32 / 20.0],
                chain: 0,
                start: 0.0,
                points: Vec::new(),
                route: None,
            });
        }
        let count = read.varint()? as usize;
        let mut routes = Vec::with_capacity(count.min(1 << 16));
        for _ in 0..count {
            let key = u32::from_le_bytes(read.take::<4>()?);
            let [speed, volume] = read.take::<2>()?;
            routes.push((key, speed, volume));
        }
        let mut ends: std::collections::HashMap<(usize, [i32; 2]), i64> = std::collections::HashMap::new();
        let ruler = RoadTile { id, jurisdiction, lines: Vec::new(), glow: None };
        let count = read.varint()? as usize;
        let mut lines = Vec::with_capacity(count.min(1 << 16));
        let mut last = [0i64; 2];
        for _ in 0..count {
            let which = read.varint()? as usize;
            let description = descriptions.get(which).ok_or("corrupt: a line of no description")?;
            let chain = u32::try_from(read.varint()?).map_err(|_| "corrupt: a chain out of range")?;
            let start = read.varint()? as f32 / 10.0;
            let points_count = read.varint()? as usize;
            let mut points = Vec::with_capacity(points_count.min(1 << 16));
            for _ in 0..points_count {
                for slot in &mut last {
                    *slot += unzigzag(read.varint()?);
                }
                let point = [i32::try_from(last[0]), i32::try_from(last[1])];
                match point {
                    [Ok(east), Ok(north)] => points.push([east, north]),
                    _ => return Err("corrupt: a point is off the lattice".into()),
                }
            }
            let route = match read.varint()? {
                0 => None,
                word => {
                    let (number, falls, continues) = ((word - 1) as usize / 4, (word - 1) & 1 == 1, (word - 1) & 2 == 2);
                    let &(key, speed, volume) = routes.get(number).ok_or("corrupt: a line of no route")?;
                    let first = (number, *points.first().ok_or("corrupt: a line of no points")?);
                    let mut along = Vec::with_capacity(points.len());
                    let shift = route_shift(id.level);
                    along.push(match continues {
                        true => *ends.get(&first).ok_or("corrupt: a line begins where no line on its route does")?,
                        false => unzigzag(read.varint()?) << shift,
                    });
                    for n in 1..points.len() {
                        let chord = ruler.chord(points[n - 1], points[n]);
                        let step = unzigzag(read.varint()?);
                        along.push(along[n - 1] + (if falls { step - chord } else { step + chord } << shift));
                    }
                    ends.insert(first, along[0]);
                    ends.insert((number, points[points.len() - 1]), along[points.len() - 1]);
                    Some(Route { key, speed, volume, along })
                }
            };
            lines.push(Line { chain, start, points, route, ..description.clone() });
        }
        if read.at != body.len() {
            return Err("corrupt: bytes after the last line".into());
        }
        // The land's light, from the finest level of the table's.
        let (_, words) = RoadTile::cells(file)?;
        let glow = match words.get(crate::grid::GLOW_WORD).copied().unwrap_or(0) as usize {
            0 => None,
            at => Some(
                words
                    .get(at..at + GLOW * GLOW)
                    .ok_or("corrupt: the table ends inside the land's light")?
                    .iter()
                    .map(|word| [*word as u8, (word >> 8) as u8, (word >> 16) as u8, (word >> 24) as u8])
                    .collect(),
            ),
        };
        Ok(RoadTile { id, jurisdiction, lines, glow })
    }
}

fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

fn unzigzag(v: u64) -> i64 {
    (v >> 1) as i64 ^ -((v & 1) as i64)
}

fn varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let slice = self.bytes.get(self.at..self.at + N).ok_or("corrupt: the body ends early")?;
        self.at += N;
        Ok(slice.try_into().expect("N bytes"))
    }

    fn varint(&mut self) -> Result<u64, String> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let [byte] = self.take::<1>()?;
            value |= ((byte & 0x7f) as u64) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err("corrupt: a number runs on".into())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn line(class: Class, width: f32, points: &[[i32; 2]]) -> Line {
        Line {
            class,
            surface: Surface::usual(class),
            style: Style::Plain,
            lanes: 2,
            one_way: false,
            basis: Basis::default(),
            min_level: 11,
            width,
            shoulders: [0.0; 2],
            chain: 7,
            lit: false,
            start: 0.0,
            points: points.to_vec(),
            route: None,
        }
    }

    pub fn tile(lines: Vec<Line>) -> RoadTile {
        RoadTile { lines, jurisdiction: Jurisdiction::UsCa, ..RoadTile::empty(TileId::containing(13, 37.4611, -122.115)) }
    }

    #[test]
    fn round_trips() {
        let mut motorway = line(Class::Motorway, 24.4, &[[-300, 20], [8000, 9000], [20000, 16384]]);
        motorway.style = Style::UsCaHighway;
        motorway.lanes = 5;
        motorway.one_way = true;
        motorway.basis = Basis { width: false, lanes: true, surface: true };
        motorway.shoulders = [3.05, 3.05];
        // Under 2^16: the table's bits 16-31 say more (`grid`).
        motorway.chain = 0xbeef;
        motorway.start = 1234.5;
        motorway.route = Some(Route { key: 0xfeed_f00d, speed: 21, volume: 219, along: vec![-32, 1_000_000, 3_000_000] });
        let mut street = line(Class::Street, 10.4, &[[0, 0], [100, 50]]);
        street.lit = true;
        // On the same route, on from where the first ends, the other way.
        let mut on = motorway.clone();
        on.points = vec![[20000, 16384], [20400, 17000], [20100, 18000]];
        on.route = Some(Route { key: 0xfeed_f00d, speed: 21, volume: 219, along: vec![3_000_000, 2_990_016, 2_700_000] });
        let mut tile = tile(vec![motorway, line(Class::Path, 1.5, &[[0, 0], [1, -1]]), street, on]);
        assert_eq!(RoadTile::decode(&tile.encode()), Ok(tile.clone()));
        assert_eq!(RoadTile::jurisdiction(&tile.encode()), Ok(Jurisdiction::UsCa));
        tile.glow = Some((0..GLOW * GLOW).map(|n| [(n % 251) as u8, (n % 7) as u8, (n % 5) as u8, (n % 3) as u8]).collect());
        assert_eq!(RoadTile::decode(&tile.encode()), Ok(tile.clone()));
        assert!((glow_value(glow_byte(5.0, 0), 0) - 5.0).abs() < 0.2);
        let empty = RoadTile::empty(tile.id);
        assert_eq!(RoadTile::decode(&empty.encode()), Ok(empty));
    }

    #[test]
    fn rejects_other_files() {
        assert!(RoadTile::decode(b"not a tile of roads at all").is_err());
        let mut file = tile(vec![line(Class::Street, 10.0, &[[0, 0], [100, 100]])]).encode();
        let whole = file.clone();
        file[4] = VERSION + 1;
        assert!(RoadTile::decode(&file).is_err());
        assert!(RoadTile::decode(&whole[..whole.len() - 3]).is_err());
        assert!(RoadTile::cells(&whole[..whole.len() - 3]).is_err());
    }

    #[test]
    fn a_tile_carries_the_table_the_shader_reads() {
        let tile = tile(vec![line(Class::Street, 10.0, &[[0, 0], [100, 100]])]);
        let (id, words) = RoadTile::cells(&tile.encode()).unwrap();
        assert_eq!(id, tile.id);
        let mut built = crate::grid::build(&tile).words;
        crate::grid::near_first(&mut built, id);
        assert_eq!(words, built);
    }

    #[test]
    fn a_point_is_on_a_road_within_half_its_width() {
        // A street 10 m wide running north through the middle.
        let tile = tile(vec![line(Class::Street, 10.0, &[[8192, 0], [8192, 16384]])]);
        let (lat, lon) = tile.position([8192, 8192]);
        let east = |metres: f64| lon + metres / metres_per_degree(lat)[0];
        assert_eq!(tile.at(lat, lon).len(), 1);
        let right = tile.at(lat, east(4.0));
        assert!((right[0].1 - 4.0).abs() < 0.01, "{}", right[0].1);
        assert!((tile.at(lat, east(-4.0))[0].1 + 4.0).abs() < 0.01);
        assert!(tile.at(lat, east(6.0)).is_empty());
        assert_eq!(tile.near(lat, east(6.0), 2.0).len(), 1);
    }

    #[test]
    fn lattices_nest_and_a_degree_is_as_long_as_it_is() {
        let (lat, lon) = (37.4611, -122.115);
        let fine = lattice(13, lat, lon);
        let coarse = lattice(12, lat, lon);
        assert!((fine[0] - 2 * coarse[0]).abs() <= 1 && (fine[1] - 2 * coarse[1]).abs() <= 1);
        // A degree of latitude is 110,574 m at the equator and 111,694
        // at the poles; of longitude 111,320 m at the equator.
        assert!((metres_per_degree(0.0)[1] - 110_574.0).abs() < 1.0);
        assert!((metres_per_degree(90.0)[1] - 111_694.0).abs() < 1.0);
        assert!((metres_per_degree(0.0)[0] - 111_320.0).abs() < 1.0);
    }
}
