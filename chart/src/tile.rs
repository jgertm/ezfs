//! A tile of the map's own data: the airspace, the major roads, the
//! towns, the VFR waypoints and the built-up land that reach one tile
//! of the terrain's quadtree at `LEVEL`. `//assets/chart` writes the
//! tiles; the page reads them with the terrain's tiles of the place.
//!
//! # The file
//!
//! | bytes | content                                        |
//! |-------|------------------------------------------------|
//! | 4     | magic, "FSCH"                                  |
//! | 1     | format version                                 |
//! | 1     | level                                          |
//! | 2     | zero                                           |
//! | 4     | x, little endian                               |
//! | 4     | y, little endian                               |
//! | rest  | the body, deflated                             |
//!
//! The body is a `Body` in postcard (<https://postcard.jamesmunns.com>):
//! whole numbers are LEB128 varints, signed ones zigzagged first. A
//! position is latitude and longitude, WGS 84, in whole `UNIT`s of a
//! degree; in a line or ring, each position after the first is the
//! difference from the one before.
//!
//! An airspace that reaches several tiles is whole in each, with the
//! same `id`; a reader keeps one. A road is whole in each tile it
//! reaches. A town and a waypoint are in the tile they are in.
//!
//! The roads and the towns are a database derived from OpenStreetMap,
//! under the Open Database License; the airspace and the waypoints are
//! the FAA's, in the public domain.

use serde::{Deserialize, Serialize};

const MAGIC: &[u8; 4] = b"FSCH";
const VERSION: u8 = 1;
const HEADER: usize = 16;

/// The level of the terrain's quadtree the tiles are at: 0.35 degrees
/// a side, 39 km north to south.
pub const LEVEL: u8 = 9;

/// A position's unit, degrees: 1.1 m north to south.
pub const UNIT: f64 = 1e-5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Class {
    B,
    C,
    D,
    /// A class E surface area.
    E,
}

/// One volume of controlled airspace: a sector of a class B or C, or a
/// class D or E surface area.
#[derive(Clone, Debug, PartialEq)]
pub struct Airspace {
    /// The same in every tile it is in.
    pub id: u32,
    pub class: Class,
    /// Feet above mean sea level; None at the surface.
    pub floor: Option<u32>,
    /// Feet above mean sea level.
    pub ceiling: u32,
    /// Outer edges and holes, [lat, lon] degrees, each closed.
    pub rings: Vec<Vec<[f64; 2]>>,
}

impl Airspace {
    /// Its limits as a chart writes them: the ceiling over the floor in
    /// hundreds of feet, "100/40" or "100/SFC"; a class D's or E's
    /// ceiling alone, in brackets.
    pub fn limits(&self) -> String {
        let hundreds = |ft: u32| (ft as f64 / 100.0).round() as u32;
        match (self.class, self.floor) {
            (Class::D | Class::E, _) => format!("[{}]", hundreds(self.ceiling)),
            (_, None) => format!("{}/SFC", hundreds(self.ceiling)),
            (_, Some(floor)) => format!("{}/{}", hundreds(self.ceiling), hundreds(floor)),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Road {
    /// A motorway; else a trunk road.
    pub motorway: bool,
    pub points: Vec<[f64; 2]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Town {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub population: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Waypoint {
    pub ident: String,
    /// The name a chart gives it, where the data has one.
    pub name: Option<String>,
    pub lat: f64,
    pub lon: f64,
}

/// An outline of built-up land, [lat, lon] degrees.
#[derive(Clone, Debug, PartialEq)]
pub struct Built {
    pub ring: Vec<[f64; 2]>,
}

/// A tile, as read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChartTile {
    pub level: u8,
    pub x: u32,
    pub y: u32,
    pub airspace: Vec<Airspace>,
    pub roads: Vec<Road>,
    pub towns: Vec<Town>,
    pub waypoints: Vec<Waypoint>,
    pub built: Vec<Built>,
}

#[derive(Serialize, Deserialize)]
struct Body {
    airspace: Vec<(u32, Class, Option<u32>, u32, Vec<Vec<i32>>)>,
    roads: Vec<(bool, Vec<i32>)>,
    towns: Vec<(String, i32, i32, u32)>,
    waypoints: Vec<(String, Option<String>, i32, i32)>,
    built: Vec<Vec<i32>>,
}

fn unit(v: f64) -> i32 {
    (v / UNIT).round() as i32
}

fn pack(points: &[[f64; 2]]) -> Vec<i32> {
    let mut last = [0, 0];
    let mut out = Vec::with_capacity(points.len() * 2);
    for p in points {
        let q = [unit(p[0]), unit(p[1])];
        out.extend([q[0] - last[0], q[1] - last[1]]);
        last = q;
    }
    out
}

fn unpack(packed: &[i32]) -> Vec<[f64; 2]> {
    let mut last = [0i32, 0];
    packed.chunks_exact(2).map(|d| {
        last = [last[0] + d[0], last[1] + d[1]];
        [last[0] as f64 * UNIT, last[1] as f64 * UNIT]
    }).collect()
}

impl ChartTile {
    pub fn encode(&self) -> Vec<u8> {
        let body = Body {
            airspace: self.airspace.iter().map(|a| (a.id, a.class, a.floor, a.ceiling, a.rings.iter().map(|r| pack(r)).collect())).collect(),
            roads: self.roads.iter().map(|r| (r.motorway, pack(&r.points))).collect(),
            towns: self.towns.iter().map(|t| (t.name.clone(), unit(t.lat), unit(t.lon), t.population)).collect(),
            waypoints: self.waypoints.iter().map(|w| (w.ident.clone(), w.name.clone(), unit(w.lat), unit(w.lon))).collect(),
            built: self.built.iter().map(|b| pack(&b.ring)).collect(),
        };
        let raw = postcard::to_allocvec(&body).expect("a tile's body serialises");
        let mut out = Vec::with_capacity(HEADER + raw.len() / 3);
        out.extend_from_slice(MAGIC);
        out.extend([VERSION, self.level, 0, 0]);
        out.extend(self.x.to_le_bytes());
        out.extend(self.y.to_le_bytes());
        out.extend(miniz_oxide::deflate::compress_to_vec(&raw, 9));
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<ChartTile, String> {
        if bytes.len() < HEADER || &bytes[..4] != MAGIC {
            return Err("not a chart tile".into());
        }
        if bytes[4] != VERSION {
            return Err(format!("chart tile format {}, not {VERSION}", bytes[4]));
        }
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let raw = miniz_oxide::inflate::decompress_to_vec(&bytes[HEADER..]).map_err(|e| format!("chart tile: {e:?}"))?;
        let body: Body = postcard::from_bytes(&raw).map_err(|e| format!("chart tile: {e}"))?;
        let at = |v: i32| v as f64 * UNIT;
        Ok(ChartTile {
            level: bytes[5],
            x: word(8),
            y: word(12),
            airspace: body.airspace.into_iter().map(|(id, class, floor, ceiling, rings)| Airspace { id, class, floor, ceiling, rings: rings.iter().map(|r| unpack(r)).collect() }).collect(),
            roads: body.roads.into_iter().map(|(motorway, p)| Road { motorway, points: unpack(&p) }).collect(),
            towns: body.towns.into_iter().map(|(name, lat, lon, population)| Town { name, lat: at(lat), lon: at(lon), population }).collect(),
            waypoints: body.waypoints.into_iter().map(|(ident, name, lat, lon)| Waypoint { ident, name, lat: at(lat), lon: at(lon) }).collect(),
            built: body.built.into_iter().map(|p| Built { ring: unpack(&p) }).collect(),
        })
    }
}

/// The tiles' data together: an airspace in several tiles once.
pub fn merge<'a>(tiles: impl IntoIterator<Item = &'a ChartTile>) -> crate::Data {
    let mut data = crate::Data::default();
    let mut seen = std::collections::BTreeSet::new();
    for tile in tiles {
        data.airspace.extend(tile.airspace.iter().filter(|a| seen.insert(a.id)).cloned());
        data.roads.extend(tile.roads.iter().cloned());
        data.towns.extend(tile.towns.iter().cloned());
        data.waypoints.extend(tile.waypoints.iter().cloned());
        data.built.extend(tile.built.iter().cloned());
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_reads_back_as_written() {
        let tile = ChartTile {
            level: LEVEL,
            x: 165,
            y: 362,
            airspace: vec![Airspace { id: 7, class: Class::B, floor: Some(4000), ceiling: 10000, rings: vec![vec![[37.5, -122.3], [37.6, -122.3], [37.6, -122.2], [37.5, -122.3]]] }],
            roads: vec![Road { motorway: true, points: vec![[37.44, -122.11], [37.45, -122.12]] }],
            towns: vec![Town { name: "Palo Alto".into(), lat: 37.44188, lon: -122.14302, population: 68572 }],
            waypoints: vec![Waypoint { ident: "VPBBV".into(), name: None, lat: 37.49355, lon: -122.45482 }],
            built: vec![Built { ring: vec![[37.4, -122.1], [37.41, -122.1], [37.41, -122.09]] }],
        };
        let back = ChartTile::decode(&tile.encode()).unwrap();
        assert_eq!(back.encode(), tile.encode());
        assert_eq!((back.towns[0].name.as_str(), back.airspace[0].floor), ("Palo Alto", Some(4000)));
        assert!((back.waypoints[0].lat - 37.49355).abs() < UNIT / 2.0);
    }

    #[test]
    fn limits_read_as_a_chart_writes_them() {
        let a = |class, floor, ceiling| Airspace { id: 0, class, floor, ceiling, rings: vec![] }.limits();
        assert_eq!(a(Class::B, Some(4000), 10000), "100/40");
        assert_eq!(a(Class::B, None, 10000), "100/SFC");
        assert_eq!(a(Class::D, None, 1500), "[15]");
    }
}
