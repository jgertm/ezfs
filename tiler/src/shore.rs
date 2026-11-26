//! What a map says is water: the coastline and the outlines of waters
//! inland, cut from OpenStreetMap. `<set>.shore`, written by `tiler
//! shore` and read by `tiler block`; `hydro` turns it into the tiles'
//! water.
//!
//! Elevation data does not say what is water. A lidar survey has the
//! mud of a tidal flat as it lay at low tide and the water beside it at
//! whatever level it stood that hour, and a height cannot tell a flat
//! below sea level from a diked field below sea level. A map can.
//!
//! From OpenStreetMap this takes:
//!
//! - **The coastline**, every way tagged `natural=coastline`. By the
//!   map's convention it is the mean high water spring line, drawn with
//!   the land on its left and the sea on its right
//!   (<https://wiki.openstreetmap.org/wiki/Tag:natural%3Dcoastline>).
//!   Everything on its right is tidal: sea, or ground the tide covers.
//! - **Waters inland**: closed ways and multipolygon relations tagged
//!   `natural=water`, `landuse=reservoir`, `landuse=salt_pond`,
//!   `waterway=riverbank` or `waterway=dock`, unless tagged
//!   intermittent, seasonal, covered, underground or in a tunnel. Each
//!   is one of three kinds, `Kind` below.
//!
//! Positions are OpenStreetMap's "WGS 84", taken as this simulation's
//! (README, World): good to a few metres at best.
//!
//! The file is a database derived from OpenStreetMap, under the Open
//! Database License 1.0, and carries the notice. README, "Terrain
//! tiles", says what that means for the tiles made from it.
//!
//! The file: `FSSH`, a version byte, then a zlib stream of, all little
//! endian:
//!
//! | content | |
//! |---|---|
//! | u32 length, UTF-8 | the notice OpenStreetMap asks for |
//! | i64 | when the OpenStreetMap file was cut, seconds since 1970 |
//! | u32 count, lines | the coastline |
//! | u32 count, shapes | the waters inland |
//!
//! A line is a u32 count and that many points, each latitude then
//! longitude as i32 in units of 1e-7 degrees, OpenStreetMap's own. A
//! shape is a u8 kind (0 still, 1 tidal, 2 running), an f32 surface
//! level in metres above sea level (the EGM2008 geoid) for a still
//! water, an i64 OpenStreetMap id (negative for a relation), and a u32
//! count of lines: its outer and inner rings in any order, any ring
//! possibly in several pieces. What is inside is what a line from
//! outside crosses an odd number of times.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::inflate::decompress_to_vec_zlib;
use osmpbf::{BlobDecode, BlobReader, Element, ElementReader, RelMemberType};

use crate::source::Bounds;

const MAGIC: &[u8; 4] = b"FSSH";
const VERSION: u8 = 1;

/// What must be said wherever OpenStreetMap's data, or anything made
/// from it, is shown. <https://www.openstreetmap.org/copyright>
pub const ATTRIBUTION: &str = "© OpenStreetMap contributors, Open Database License 1.0, \
                               https://www.openstreetmap.org/copyright";

/// Degrees in a unit of the file's positions.
pub const UNIT: f64 = 1e-7;

/// A point: latitude and longitude in units of `UNIT`.
pub type Point = [i32; 2];
pub type Line = Vec<Point>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A lake, a pond, a reservoir, a salt pond: level, at the height
    /// given, m above sea level. NaN until `hydro::levels` has found it
    /// in the elevation data.
    Still(f32),
    /// Tagged `tidal=yes`: open to the sea, and at sea level.
    Tidal,
    /// A river, a stream, a canal: its surface slopes, and is wherever
    /// the elevation data has it.
    Running,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub kind: Kind,
    /// The way's id in OpenStreetMap, or minus the relation's.
    pub id: i64,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shore {
    pub attribution: String,
    /// When the OpenStreetMap file was cut, seconds since 1970.
    pub snapshot: i64,
    pub coast: Vec<Line>,
    pub shapes: Vec<Shape>,
}

/// Latitude and longitude of a point, degrees.
pub fn degrees(point: Point) -> (f64, f64) {
    (point[0] as f64 * UNIT, point[1] as f64 * UNIT)
}

fn unit(degrees: f64) -> i32 {
    (degrees / UNIT).round() as i32
}

/// What kind of water a way's or a relation's tags make it, if any.
fn kind<'a>(tags: impl Iterator<Item = (&'a str, &'a str)>) -> Option<Kind> {
    let tags: HashMap<&str, &str> = tags.collect();
    let is = |key: &str, values: &[&str]| tags.get(key).is_some_and(|v| values.contains(v));
    let water = is("natural", &["water"])
        || is("landuse", &["reservoir", "salt_pond"])
        || is("waterway", &["riverbank", "dock"]);
    // Not there all year, or not under the sky.
    let absent = is("intermittent", &["yes"])
        || tags.get("seasonal").is_some_and(|&v| v != "no")
        || tags.contains_key("tunnel")
        || is("covered", &["yes"])
        || is("location", &["underground"]);
    if !water || absent {
        return None;
    }
    let running = is("waterway", &["riverbank"])
        || tags.get("water").is_some_and(|v| {
            v.split(';').any(|v| {
                matches!(v.trim(), "river" | "stream" | "canal" | "drain" | "ditch" | "tidal_channel" | "rapids" | "lock")
            })
        });
    Some(if is("tidal", &["yes"]) {
        Kind::Tidal
    } else if running {
        Kind::Running
    } else {
        Kind::Still(f32::NAN)
    })
}

fn describe(path: &Path, e: impl std::fmt::Display) -> String {
    format!("{}: {e}", path.display())
}

fn merge<T>(mut a: Vec<T>, mut b: Vec<T>) -> Vec<T> {
    a.append(&mut b);
    a
}

/// When the file was cut, as its header says.
fn snapshot(path: &Path) -> Result<i64, String> {
    for blob in BlobReader::from_path(path).map_err(|e| describe(path, e))? {
        let blob = blob.map_err(|e| describe(path, e))?;
        if let BlobDecode::OsmHeader(header) = blob.decode().map_err(|e| describe(path, e))? {
            return header
                .osmosis_replication_timestamp()
                .ok_or_else(|| describe(path, "its header has no timestamp"));
        }
    }
    Err(describe(path, "no header"))
}

/// A closed outline in pieces: every node an even number of line ends.
fn closed(lines: &[&Vec<i64>]) -> bool {
    let mut ends: HashMap<i64, u32> = HashMap::new();
    for line in lines {
        if let (Some(&first), Some(&last)) = (line.first(), line.last()) {
            *ends.entry(first).or_default() += 1;
            *ends.entry(last).or_default() += 1;
        }
    }
    !lines.is_empty() && ends.values().all(|n| n % 2 == 0)
}

/// What came of an OpenStreetMap file, and what was left out.
pub struct Cut {
    pub shore: Shore,
    /// Waters whose outline does not close or has nodes or ways missing
    /// from the file: left out.
    pub broken: usize,
}

/// The coastline of the whole file and the waters that reach into
/// `bounds`. Reads the file three times, because it holds nodes before
/// the ways that use them and ways before the relations that use those.
pub fn from_osm(path: &Path, bounds: Bounds) -> Result<Cut, String> {
    let read = || ElementReader::from_path(path).map_err(|e| describe(path, e));

    // Multipolygons of water, and the ways they are made of.
    let relations: Vec<(i64, Kind, Vec<i64>)> = read()?
        .par_map_reduce(
            |element| match element {
                Element::Relation(r) if r.tags().any(|(k, v)| k == "type" && v == "multipolygon") => kind(r.tags())
                    .map(|kind| {
                        let ways = r
                            .members()
                            .filter(|m| m.member_type == RelMemberType::Way)
                            .map(|m| m.member_id)
                            .collect();
                        (r.id(), kind, ways)
                    })
                    .into_iter()
                    .collect(),
                _ => Vec::new(),
            },
            Vec::new,
            merge,
        )
        .map_err(|e| describe(path, e))?;
    let members: HashSet<i64> = relations.iter().flat_map(|(_, _, ways)| ways.iter().copied()).collect();

    // Those ways, the coastline, and the waters that are one closed way.
    struct Way {
        id: i64,
        nodes: Vec<i64>,
        coast: bool,
        water: Option<Kind>,
    }
    let ways: Vec<Way> = read()?
        .par_map_reduce(
            |element| match element {
                Element::Way(w) => {
                    let coast = w.tags().any(|(k, v)| k == "natural" && v == "coastline");
                    let water = kind(w.tags());
                    (coast || water.is_some() || members.contains(&w.id()))
                        .then(|| Way { id: w.id(), nodes: w.refs().collect(), coast, water })
                        .into_iter()
                        .collect()
                }
                _ => Vec::new(),
            },
            Vec::new,
            merge,
        )
        .map_err(|e| describe(path, e))?;
    let wanted: HashSet<i64> = ways.iter().flat_map(|w| w.nodes.iter().copied()).collect();

    let positions: HashMap<i64, Point> = read()?
        .par_map_reduce(
            |element| {
                let node = |id: i64, lat: f64, lon: f64| wanted.contains(&id).then(|| (id, [unit(lat), unit(lon)]));
                match element {
                    Element::Node(n) => node(n.id(), n.lat(), n.lon()).into_iter().collect(),
                    Element::DenseNode(n) => node(n.id(), n.lat(), n.lon()).into_iter().collect(),
                    _ => Vec::new(),
                }
            },
            Vec::new,
            merge,
        )
        .map_err(|e| describe(path, e))?
        .into_iter()
        .collect();

    let by_id: HashMap<i64, &Way> = ways.iter().map(|w| (w.id, w)).collect();
    let line = |nodes: &Vec<i64>| nodes.iter().map(|id| positions.get(id).copied()).collect::<Option<Line>>();
    let reaches = |lines: &[Line]| {
        let unit_bounds = [bounds.south, bounds.west, bounds.north, bounds.east].map(unit);
        let (mut south, mut west, mut north, mut east) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for &[lat, lon] in lines.iter().flatten() {
            (south, west, north, east) = (south.min(lat), west.min(lon), north.max(lat), east.max(lon));
        }
        south <= unit_bounds[2] && north >= unit_bounds[0] && west <= unit_bounds[3] && east >= unit_bounds[1]
    };

    // The coastline. A way that leaves the file, at the edge of the
    // region it was cut to, ends where its nodes do.
    let mut coast: Vec<(i64, Line)> = Vec::new();
    for way in ways.iter().filter(|w| w.coast) {
        let mut piece = Line::new();
        for id in &way.nodes {
            match positions.get(id) {
                Some(&point) => piece.push(point),
                None => {
                    if piece.len() > 1 {
                        coast.push((way.id, std::mem::take(&mut piece)));
                    }
                    piece.clear();
                }
            }
        }
        if piece.len() > 1 {
            coast.push((way.id, piece));
        }
    }
    coast.sort_by_key(|&(id, _)| id);

    let mut shapes = Vec::new();
    let mut broken = 0;
    let mut shape = |id: i64, kind: Kind, outline: Option<Vec<&Vec<i64>>>| {
        let lines = outline
            .filter(|lines| closed(lines))
            .and_then(|lines| lines.into_iter().map(line).collect::<Option<Vec<Line>>>());
        match lines {
            Some(lines) if reaches(&lines) => shapes.push(Shape { kind, id, lines }),
            Some(_) => {}
            None => broken += 1,
        }
    };
    for way in &ways {
        if let Some(kind) = way.water {
            shape(way.id, kind, Some(vec![&way.nodes]));
        }
    }
    for (id, kind, members) in &relations {
        let outline = members.iter().map(|id| by_id.get(id).map(|w| &w.nodes)).collect::<Option<Vec<_>>>();
        shape(-id, *kind, outline);
    }
    shapes.sort_by_key(|s| s.id);

    Ok(Cut {
        shore: Shore {
            attribution: ATTRIBUTION.to_string(),
            snapshot: snapshot(path)?,
            coast: coast.into_iter().map(|(_, line)| line).collect(),
            shapes,
        },
        broken,
    })
}

fn put_lines(body: &mut Vec<u8>, lines: &[Line]) {
    body.extend_from_slice(&(lines.len() as u32).to_le_bytes());
    for line in lines {
        body.extend_from_slice(&(line.len() as u32).to_le_bytes());
        for point in line {
            body.extend_from_slice(&point[0].to_le_bytes());
            body.extend_from_slice(&point[1].to_le_bytes());
        }
    }
}

/// Reads the body of a file from the front.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }

    fn u32(&mut self) -> Option<usize> {
        self.take().map(|b| u32::from_le_bytes(b) as usize)
    }

    fn lines(&mut self) -> Option<Vec<Line>> {
        (0..self.u32()?)
            .map(|_| {
                (0..self.u32()?)
                    .map(|_| Some([i32::from_le_bytes(self.take()?), i32::from_le_bytes(self.take()?)]))
                    .collect()
            })
            .collect()
    }
}

impl Shore {
    pub fn encode(&self) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&(self.attribution.len() as u32).to_le_bytes());
        body.extend_from_slice(self.attribution.as_bytes());
        body.extend_from_slice(&self.snapshot.to_le_bytes());
        put_lines(&mut body, &self.coast);
        body.extend_from_slice(&(self.shapes.len() as u32).to_le_bytes());
        for shape in &self.shapes {
            let (kind, level) = match shape.kind {
                Kind::Still(level) => (0u8, level),
                Kind::Tidal => (1, 0.0),
                Kind::Running => (2, 0.0),
            };
            body.push(kind);
            body.extend_from_slice(&level.to_le_bytes());
            body.extend_from_slice(&shape.id.to_le_bytes());
            put_lines(&mut body, &shape.lines);
        }
        let mut file = MAGIC.to_vec();
        file.push(VERSION);
        file.extend_from_slice(&compress_to_vec_zlib(&body, 6));
        file
    }

    pub fn decode(file: &[u8]) -> Result<Shore, String> {
        if file.len() < 5 || &file[..4] != MAGIC {
            return Err("not a shore file".into());
        }
        if file[4] != VERSION {
            return Err(format!("unsupported shore file version {}", file[4]));
        }
        let body = decompress_to_vec_zlib(&file[5..]).map_err(|_| "corrupt shore file")?;
        let mut reader = Reader(&body);
        let mut parse = || {
            let length = reader.u32()?;
            let (text, rest) = reader.0.split_at_checked(length)?;
            let attribution = String::from_utf8(text.to_vec()).ok()?;
            reader.0 = rest;
            let snapshot = i64::from_le_bytes(reader.take()?);
            let coast = reader.lines()?;
            let shapes = (0..reader.u32()?)
                .map(|_| {
                    let [kind] = reader.take()?;
                    let level = f32::from_le_bytes(reader.take()?);
                    let kind = match kind {
                        0 => Kind::Still(level),
                        1 => Kind::Tidal,
                        2 => Kind::Running,
                        _ => return None,
                    };
                    Some(Shape { kind, id: i64::from_le_bytes(reader.take()?), lines: reader.lines()? })
                })
                .collect::<Option<Vec<Shape>>>()?;
            Some(Shore { attribution, snapshot, coast, shapes })
        };
        parse().ok_or_else(|| "corrupt shore file".to_string())
    }

    pub fn read(path: &Path) -> Result<Shore, String> {
        let file = fs::read(path).map_err(|e| describe(path, e))?;
        Shore::decode(&file).map_err(|e| describe(path, e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let shore = Shore {
            attribution: ATTRIBUTION.to_string(),
            snapshot: 1_767_302_473,
            coast: vec![vec![[375_000_000, -1_221_000_000], [375_100_000, -1_221_000_000]]],
            shapes: vec![
                Shape { kind: Kind::Still(12.5), id: 7, lines: vec![vec![[1, 2], [3, 4], [5, 6], [1, 2]]] },
                Shape { kind: Kind::Tidal, id: -9, lines: vec![vec![[1, 2], [3, 4]], vec![[3, 4], [1, 2]]] },
                Shape { kind: Kind::Running, id: 11, lines: Vec::new() },
            ],
        };
        assert_eq!(Shore::decode(&shore.encode()), Ok(shore.clone()));
        let file = shore.encode();
        assert!(Shore::decode(&file[..file.len() - 3]).is_err());
        assert!(Shore::decode(b"FSTT\x01").is_err());
    }

    #[test]
    fn tags_say_what_is_water() {
        let of = |tags: &[(&'static str, &'static str)]| kind(tags.iter().copied());
        assert_eq!(of(&[("natural", "water"), ("water", "river")]), Some(Kind::Running));
        assert_eq!(of(&[("natural", "water"), ("water", "stream;river")]), Some(Kind::Running));
        assert_eq!(of(&[("natural", "water"), ("water", "river"), ("tidal", "yes")]), Some(Kind::Tidal));
        assert!(matches!(of(&[("landuse", "salt_pond")]), Some(Kind::Still(_))));
        assert!(matches!(of(&[("natural", "water"), ("water", "reservoir")]), Some(Kind::Still(_))));
        assert_eq!(of(&[("natural", "water"), ("intermittent", "yes")]), None);
        assert_eq!(of(&[("natural", "water"), ("water", "reservoir"), ("covered", "yes")]), None);
        assert_eq!(of(&[("natural", "wetland"), ("wetland", "tidalflat")]), None);
        assert_eq!(of(&[("landuse", "basin")]), None);
    }

    #[test]
    fn an_outline_in_pieces_closes_when_every_end_meets_another() {
        let (a, b, open) = (vec![1, 2, 3], vec![3, 4, 1], vec![1, 2, 3]);
        assert!(closed(&[&a, &b]));
        assert!(!closed(&[&open]));
        assert!(closed(&[&vec![1, 2, 3, 1]]));
        assert!(!closed(&[]));
    }
}
