//! A tile of roads: every line that comes within reach of one tile of
//! the quadtree, at that tile's level of detail; and the areas of
//! pavement and the marks of paint that are not lines, an airport's
//! aprons, runways and markings.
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
//! Areas and marks are on a lattice `FINE` times finer, 2.3 mm at level
//! 13: a marking's edge is where the standard puts it to a millimetre,
//! which 0.15 m would not hold for a stripe a foot wide, and stays put
//! within a quarter of the smallest pixel the eye of an aircraft on the
//! runway sees it with.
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
//! has a dozen tiles. Version 5 groups each field's nonzero byte planes
//! before deflating (see `packing` for the layout). Version 4 grouped
//! byte planes across the whole table. Both decode to shader words.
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
//! Then the number of lines and each line:
//!
//! | size   | content                                                    |
//! |--------|------------------------------------------------------------|
//! | varint | which description                                          |
//! | varint | chain                                                      |
//! | varint | distance along the way at the line's first point, 0.1 m    |
//! | varint | number of points                                           |
//! | varints| each point's east and north, as differences from the point before; the first from the last point of the line before, or from 0, 0 |
//!
//! Then the number of areas and each area, a paved surface of any
//! outline, with holes:
//!
//! | size   | content                                                    |
//! |--------|------------------------------------------------------------|
//! | 1      | surface (`Surface`)                                        |
//! | 1      | the coarsest level the area is in                          |
//! | varint | number of versions; then each version, finest first:      |
//! | 1      | the coarsest depth of the shader's table it serves (`grid`) |
//! | varint | number of rings, then each ring: its number of points, and each point's east and north on the fine lattice, as differences from the point before, the first of the tile's areas from 0, 0 |
//!
//! A ring does not repeat its first point. The outline runs
//! anticlockwise and holes clockwise, so the pavement is on the left of
//! every side. Areas do not overlap. A version is the outline
//! straightened for the depths it serves (`grid::tolerance`); the first
//! serves the finest depth, and each the depths from its own coarsest
//! to the one before the previous version's coarsest. A version with
//! no rings leaves the area out of those depths.
//!
//! Then the number of marks and each mark, a convex quadrilateral of
//! paint, anticlockwise, laid over the areas in the order they come:
//!
//! | size   | content                                                    |
//! |--------|------------------------------------------------------------|
//! | 1      | colour (`Paint`)                                           |
//! | 1      | the coarsest level the mark is in                          |
//! | 1      | the coarsest depth it is listed at                         |
//! | varints| its four corners, east and north on the fine lattice, as differences from the corner before, the first from the last corner of the mark before or from 0, 0 |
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
//! A tile is a database derived from OpenStreetMap, under the Open
//! Database License; `ATTRIBUTION` is its notice. README, Roads.

use geodesy::WGS84;
use terrain::TileId;

use crate::class::{Class, Surface};
use crate::rules::{Jurisdiction, Style};

const MAGIC: &[u8; 4] = b"FSRD";
const VERSION: u8 = 5;

/// Cells along a side of a tile's grid of the land's light.
pub const GLOW: usize = 64;

/// The most each byte of the land's light holds: illuminance, lx, and
/// exitance, lm/m². A byte is the square root of its share of that, so
/// that dim land keeps its precision.
pub const GLOW_MOST: [f32; 2] = [32.0, 8.0];

/// A value of the land's light as a byte.
/// Channel 2, the buildings' share of the other light, is in the other
/// light's unit.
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

/// Steps of the fine lattice, which areas and marks are on, to one of
/// the lattice.
pub const FINE: i32 = 64;

/// A colour of paint laid on an area. The numbers are the file's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Paint {
    White = 0,
    Yellow = 1,
    /// The border round a marking on light pavement.
    Black = 2,
}

impl Paint {
    pub fn from_u8(n: u8) -> Option<Paint> {
        [Paint::White, Paint::Yellow, Paint::Black].get(n as usize).copied()
    }
}

/// One outline of an area, straightened for some depths of the
/// shader's table.
#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    /// The coarsest depth it serves (`grid`).
    pub coarsest: u8,
    /// Outline anticlockwise, holes clockwise, on the fine lattice.
    pub rings: Vec<Vec<[i32; 2]>>,
}

/// A paved surface of any outline: an apron, a runway.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    pub surface: Surface,
    pub min_level: u8,
    /// Finest first.
    pub versions: Vec<Version>,
}

/// A convex quadrilateral of paint: a stripe, a bar, a stroke of a
/// number.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub paint: Paint,
    pub min_level: u8,
    /// The coarsest depth of the shader's table that lists it.
    pub coarsest: u8,
    /// Anticlockwise, on the fine lattice.
    pub corners: [[i32; 2]; 4],
}

impl Area {
    /// The version that serves `depth`, if one does.
    pub fn version(&self, depth: u8) -> Option<&Version> {
        self.versions.iter().find(|version| version.coarsest <= depth)
    }
}

/// Which of a line's numbers its way's tags gave; the others are
/// rules (`rules`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Basis {
    pub width: bool,
    pub lanes: bool,
    pub surface: bool,
}

/// A piece of a way.
#[derive(Clone, Debug, PartialEq)]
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
}

#[derive(Clone, Debug, PartialEq)]
pub struct RoadTile {
    pub id: TileId,
    /// Whose rules its numbers are by: what lights it and how.
    pub jurisdiction: Jurisdiction,
    pub lines: Vec<Line>,
    pub areas: Vec<Area>,
    pub marks: Vec<Mark>,
    /// The light of the land under it: for each of `GLOW` by `GLOW`
    /// cells, rows from the south, the bytes of `glow_byte`: the street
    /// lights', the other light's, and of that the share the buildings
    /// send out of their windows. None where the land sends up no light.
    pub glow: Option<Vec<[u8; 3]>>,
}

/// Whether a point is inside rings, by the parity of the sides a ray
/// from it eastwards crosses: a side holds the points of its southern
/// end and not of its northern, so a corner on the ray is counted once.
pub fn inside(rings: &[Vec<[f64; 2]>], p: [f64; 2]) -> bool {
    let mut odd = false;
    for ring in rings {
        for n in 0..ring.len() {
            let (a, b) = (ring[n], ring[(n + 1) % ring.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) {
                let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                if x > p[0] {
                    odd = !odd;
                }
            }
        }
    }
    odd
}

/// Whether a point is in a convex quadrilateral given anticlockwise.
pub fn in_quad(corners: &[[f64; 2]; 4], p: [f64; 2]) -> bool {
    (0..4).all(|n| {
        let (a, b) = (corners[n], corners[(n + 1) % 4]);
        (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) >= 0.0
    })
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

/// Metres to a degree of longitude and of latitude at a latitude given
/// in degrees, on the ellipsoid.
pub fn metres_per_degree(lat: f64) -> [f64; 2] {
    let lat = lat.to_radians();
    [
        (WGS84.normal_radius(lat) * lat.cos()).to_radians(),
        WGS84.meridian_radius(lat).to_radians(),
    ]
}

/// Metres between a level's terrain samples, north to south: a 256th
/// of a tile's side, at the equator's length of a degree of latitude,
/// from which no latitude's differs by more than 1%.
pub fn spacing(level: u8) -> f64 {
    TileId::size_at(level) / 256.0 * metres_per_degree(0.0)[1]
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
        RoadTile { id, jurisdiction: Jurisdiction::Us, lines: Vec::new(), areas: Vec::new(), marks: Vec::new(), glow: None }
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

    /// A latitude and longitude on the tile's fine lattice.
    pub fn fine_place(&self, lat: f64, lon: f64) -> [f64; 2] {
        self.place(lat, lon).map(|v| v * FINE as f64)
    }

    /// The surface of the area a point is on, as the finest version of
    /// each area has it.
    pub fn paved(&self, lat: f64, lon: f64) -> Option<Surface> {
        let p = self.fine_place(lat, lon);
        self.areas
            .iter()
            .find(|area| {
                area.versions.first().is_some_and(|version| {
                    let rings: Vec<Vec<[f64; 2]>> = version.rings.iter().map(|ring| ring.iter().map(|q| [q[0] as f64, q[1] as f64]).collect()).collect();
                    inside(&rings, p)
                })
            })
            .map(|area| area.surface)
    }

    /// The colour of the uppermost mark at a point, if one is there.
    pub fn painted(&self, lat: f64, lon: f64) -> Option<Paint> {
        let p = self.fine_place(lat, lon);
        self.marks.iter().rev().find(|mark| in_quad(&mark.corners.map(|c| [c[0] as f64, c[1] as f64]), p)).map(|mark| mark.paint)
    }

    pub fn encode(&self) -> Vec<u8> {
        self.encode_with_table().0
    }

    /// `encode`, and the table it worked out for the file: for whoever
    /// writes tiles to hold it to what the shader can take.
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
        }
        let point = |body: &mut Vec<u8>, last: &mut [i32; 2], p: [i32; 2]| {
            for axis in 0..2 {
                varint(body, zigzag(p[axis] as i64 - last[axis] as i64));
            }
            *last = p;
        };
        let mut last = [0i32; 2];
        varint(&mut body, self.areas.len() as u64);
        for area in &self.areas {
            body.extend([area.surface as u8, area.min_level]);
            varint(&mut body, area.versions.len() as u64);
            for version in &area.versions {
                body.push(version.coarsest);
                varint(&mut body, version.rings.len() as u64);
                for ring in &version.rings {
                    varint(&mut body, ring.len() as u64);
                    for p in ring {
                        point(&mut body, &mut last, *p);
                    }
                }
            }
        }
        let mut last = [0i32; 2];
        varint(&mut body, self.marks.len() as u64);
        for mark in &self.marks {
            body.extend([mark.paint as u8, mark.min_level, mark.coarsest]);
            for p in mark.corners {
                point(&mut body, &mut last, p);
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
        let table = crate::grid::build(self);
        let words = &table.words;
        file.extend((deflated.len() as u32).to_le_bytes());
        file.extend((words.len() as u32).to_le_bytes());
        let bytes = crate::packing::pack(words);
        let cells = miniz_oxide::deflate::compress_to_vec(&bytes, 9);
        file.extend((cells.len() as u32).to_le_bytes());
        file.extend(deflated);
        file.extend(cells);
        (file, table)
    }

    /// The header's fields: the tile, the body's length inflated and
    /// deflated, and the words of the table of cells.
    fn header(file: &[u8]) -> Result<(TileId, usize, usize, usize), String> {
        if file.len() < HEADER || &file[..4] != MAGIC {
            return Err("not a tile of roads".into());
        }
        if file[4] != 4 && file[4] != VERSION {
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
    /// rest of the tile: what `grid::build` makes of the tile.
    pub fn cells(file: &[u8]) -> Result<(TileId, Vec<u32>), String> {
        let (id, _, deflated, words) = RoadTile::header(file)?;
        let size = words.checked_mul(4).filter(|&size| size <= crate::grid::MOST_BYTES).ok_or("corrupt: shader table exceeds its budget")?;
        let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(&file[HEADER + deflated..], size + crate::packing::OVERHEAD)
            .map_err(|e| format!("inflating the cells: {e}"))?;
        if file[4] == VERSION {
            return crate::packing::unpack(&bytes, words).map(|table| (id, table)).ok_or_else(|| "corrupt: invalid shader table columns".into());
        }
        if bytes.len() != words * 4 {
            return Err("corrupt: the table of cells is not as long as the header says".into());
        }
        let place = |n: usize| &bytes[n * words..(n + 1) * words];
        Ok((id, (0..words).map(|i| u32::from_le_bytes([place(0)[i], place(1)[i], place(2)[i], place(3)[i]])).collect()))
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
            });
        }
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
            lines.push(Line { chain, start, points, ..description.clone() });
        }
        let point = |read: &mut Reader, last: &mut [i64; 2]| -> Result<[i32; 2], String> {
            for slot in last.iter_mut() {
                *slot += unzigzag(read.varint()?);
            }
            match [i32::try_from(last[0]), i32::try_from(last[1])] {
                [Ok(east), Ok(north)] => Ok([east, north]),
                _ => Err("corrupt: a point is off the lattice".into()),
            }
        };
        let mut last = [0i64; 2];
        let count = read.varint()? as usize;
        let mut areas = Vec::with_capacity(count.min(1 << 16));
        for _ in 0..count {
            let [surface, min_level] = read.take::<2>()?;
            let surface = Surface::from_u8(surface).ok_or(format!("unknown surface {surface}"))?;
            let versions_count = read.varint()? as usize;
            let mut versions = Vec::with_capacity(versions_count.min(64));
            for _ in 0..versions_count {
                let [coarsest] = read.take::<1>()?;
                let rings_count = read.varint()? as usize;
                let mut rings = Vec::with_capacity(rings_count.min(1 << 16));
                for _ in 0..rings_count {
                    let points_count = read.varint()? as usize;
                    let mut ring = Vec::with_capacity(points_count.min(1 << 16));
                    for _ in 0..points_count {
                        ring.push(point(&mut read, &mut last)?);
                    }
                    rings.push(ring);
                }
                versions.push(Version { coarsest, rings });
            }
            areas.push(Area { surface, min_level, versions });
        }
        let mut last = [0i64; 2];
        let count = read.varint()? as usize;
        let mut marks = Vec::with_capacity(count.min(1 << 16));
        for _ in 0..count {
            let [paint, min_level, coarsest] = read.take::<3>()?;
            let paint = Paint::from_u8(paint).ok_or(format!("unknown paint {paint}"))?;
            let mut corners = [[0; 2]; 4];
            for corner in &mut corners {
                *corner = point(&mut read, &mut last)?;
            }
            marks.push(Mark { paint, min_level, coarsest, corners });
        }
        if read.at != body.len() {
            return Err("corrupt: bytes after the last mark".into());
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
                    .map(|word| [*word as u8, (word >> 8) as u8, (word >> 16) as u8])
                    .collect(),
            ),
        };
        Ok(RoadTile { id, jurisdiction, lines, areas, marks, glow })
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
        }
    }

    pub fn tile(lines: Vec<Line>) -> RoadTile {
        RoadTile { lines, jurisdiction: Jurisdiction::UsCa, ..RoadTile::empty(TileId::containing(13, 37.4611, -122.115)) }
    }

    /// Where `apron` has its south-west corner, on the lattice.
    pub const APRON: [i32; 2] = [3750, 5625];

    /// A square apron 200 m across with a square hole in it, in two
    /// versions, and a stripe of white paint on it and a yellow one
    /// beside.
    pub fn apron() -> RoadTile {
        let mut tile = tile(Vec::new());
        let metres = tile.metres(tile.id.south() + tile.id.size() / 2.0);
        // Fine-lattice steps to a metre, east and north.
        let per = [FINE as f64 / metres[0], FINE as f64 / metres[1]];
        let at = |e: f64, n: f64| [(APRON[0] as f64 * FINE as f64 + e * per[0]).round() as i32, (APRON[1] as f64 * FINE as f64 + n * per[1]).round() as i32];
        let square = |lo: f64, hi: f64, clockwise: bool| {
            let mut ring = vec![at(lo, lo), at(hi, lo), at(hi, hi), at(lo, hi)];
            if clockwise {
                ring.reverse();
            }
            ring
        };
        tile.areas.push(Area {
            surface: Surface::Concrete,
            min_level: 9,
            versions: vec![
                Version { coarsest: 6, rings: vec![square(0.0, 200.0, false), square(80.0, 120.0, true)] },
                Version { coarsest: 0, rings: vec![square(0.0, 200.0, false)] },
            ],
        });
        tile.marks.push(Mark { paint: Paint::White, min_level: 11, coarsest: 4, corners: [at(20.0, 49.85), at(60.0, 49.85), at(60.0, 50.15), at(20.0, 50.15)] });
        tile.marks.push(Mark { paint: Paint::Yellow, min_level: 12, coarsest: 6, corners: [at(30.0, 10.0), at(31.0, 10.0), at(31.0, 40.0), at(30.0, 40.0)] });
        tile
    }

    #[test]
    fn round_trips() {
        let mut motorway = line(Class::Motorway, 24.4, &[[-300, 20], [8000, 9000], [20000, 16384]]);
        motorway.style = Style::UsCaHighway;
        motorway.lanes = 5;
        motorway.one_way = true;
        motorway.basis = Basis { width: false, lanes: true, surface: true };
        motorway.shoulders = [3.05, 3.05];
        // Under 2^31: the table's bit 31 says a segment is lit (`grid`).
        motorway.chain = 0x5ead_beef;
        motorway.start = 1234.5;
        let mut street = line(Class::Street, 10.4, &[[0, 0], [100, 50]]);
        street.lit = true;
        let mut tile = tile(vec![motorway, line(Class::Path, 1.5, &[[0, 0], [1, -1]]), street]);
        assert_eq!(RoadTile::decode(&tile.encode()), Ok(tile.clone()));
        assert_eq!(RoadTile::jurisdiction(&tile.encode()), Ok(Jurisdiction::UsCa));
        tile.glow = Some((0..GLOW * GLOW).map(|n| [(n % 251) as u8, (n % 7) as u8, (n % 5) as u8]).collect());
        assert_eq!(RoadTile::decode(&tile.encode()), Ok(tile.clone()));
        assert!((glow_value(glow_byte(5.0, 0), 0) - 5.0).abs() < 0.2);
        let empty = RoadTile::empty(tile.id);
        assert_eq!(RoadTile::decode(&empty.encode()), Ok(empty));
        let mut apron = apron();
        assert_eq!(RoadTile::decode(&apron.encode()), Ok(apron.clone()));
        apron.glow = Some(vec![[3, 4, 2]; GLOW * GLOW]);
        assert_eq!(RoadTile::decode(&apron.encode()), Ok(apron));
    }

    #[test]
    fn a_point_is_paved_inside_an_outline_and_not_in_its_holes() {
        let tile = apron();
        let metres = tile.metres(tile.id.south() + tile.id.size() / 2.0);
        let (lat0, lon0) = tile.position(APRON);
        let at = |e: f64, n: f64| (lat0 + n / metres_per_degree(lat0)[1], lon0 + e / metres_per_degree(lat0)[0]);
        let _ = metres;
        let paved = |e: f64, n: f64| {
            let (lat, lon) = at(e, n);
            tile.paved(lat, lon)
        };
        assert_eq!(paved(10.0, 10.0), Some(Surface::Concrete));
        assert_eq!(paved(100.0, 100.0), None);
        assert_eq!(paved(-1.0, 10.0), None);
        assert_eq!(paved(199.0, 199.0), Some(Surface::Concrete));
        let (lat, lon) = at(40.0, 50.0);
        assert_eq!(tile.painted(lat, lon), Some(Paint::White));
        let (lat, lon) = at(40.0, 51.0);
        assert_eq!(tile.painted(lat, lon), None);
    }

    #[test]
    fn rejects_other_files() {
        assert!(RoadTile::decode(b"not a tile of roads at all").is_err());
        let mut file = tile(vec![line(Class::Street, 10.0, &[[0, 0], [100, 100]])]).encode();
        let whole = file.clone();
        file[4] = 9;
        assert!(RoadTile::decode(&file).is_err());
        assert!(RoadTile::decode(&whole[..whole.len() - 3]).is_err());
        assert!(RoadTile::cells(&whole[..whole.len() - 3]).is_err());
    }

    #[test]
    fn a_tile_carries_the_table_the_shader_reads() {
        let tile = tile(vec![line(Class::Street, 10.0, &[[0, 0], [100, 100]])]);
        let (id, words) = RoadTile::cells(&tile.encode()).unwrap();
        assert_eq!(id, tile.id);
        assert_eq!(words, crate::grid::build(&tile).words);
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
