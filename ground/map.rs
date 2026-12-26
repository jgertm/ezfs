//! What the map says covers the ground: areas and roads, read in one
//! step for all blocks, and the file each block's share of them is in.
//!
//! The file is little-endian i32s: the count of areas, and for each its
//! `Cover`, its count of rings and each ring's count of corners and
//! corners, latitude and longitude in 10⁻⁷ degree; the count of roads'
//! pieces, and for each half its paved width in mm, whether a pavement
//! runs beside it (0 or 1) and its two ends.

use std::collections::HashMap;

use osmpbf::Element;
use road_design::{Class, Jurisdiction, rules};
use terrain::{TileId, metres_per_degree};

pub type Point = (f64, f64); // latitude, longitude

/// South, west, north and east, degrees.
pub type Bounds = [f64; 4];

/// What an area says of the ground in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Cover {
    /// Nothing: how built up it is, the buildings say.
    Unsaid = 0,
    /// Among homes.
    Homes,
    /// Among shops and offices.
    Shops,
    /// Among factories, warehouses, tracks and docks.
    Works,
    /// The grounds of a school or a hospital.
    Campus,
    /// Left as it is.
    Land,
    Lawn,
    /// Part lawn and part land as it is.
    Park,
    Parking,
    /// Paved for people on foot, or a court.
    Plaza,
}

pub const COVERS: [Cover; 10] = [
    Cover::Unsaid,
    Cover::Homes,
    Cover::Shops,
    Cover::Works,
    Cover::Campus,
    Cover::Land,
    Cover::Lawn,
    Cover::Park,
    Cover::Parking,
    Cover::Plaza,
];

/// Whether the wiki's value of `surface` is one that is not paved.
fn soft(surface: &str) -> bool {
    matches!(surface, "grass" | "dirt" | "earth" | "ground" | "gravel" | "fine_gravel" | "unpaved" | "sand" | "water")
}

/// How wide a taxiway is where the map does not say, m: 35 ft, taxiway design
/// group 2 of FAA AC 150/5300-13B, table 4-2.
const TAXIWAY: f64 = 10.7;

/// The cover an area's tags say, by the wiki's values.
pub fn cover_of<'a>(tags: impl Iterator<Item = (&'a str, &'a str)>) -> Option<Cover> {
    let tags: HashMap<&str, &str> = tags.collect();
    let tag = |key: &str| tags.get(key).copied().unwrap_or("");
    if !tag("building").is_empty() || tag("location") == "underground" {
        return None;
    }
    let hard = matches!(tag("surface"), "asphalt" | "concrete" | "paved" | "acrylic" | "paving_stones")
        || matches!(tag("sport"), "tennis" | "basketball" | "pickleball" | "netball" | "skateboard");
    Some(match (tag("amenity"), tag("leisure"), tag("landuse"), tag("natural")) {
        ("parking", ..) if !matches!(tag("parking"), "underground" | "multi-storey" | "rooftop") => Cover::Parking,
        ("school" | "university" | "college" | "hospital" | "kindergarten", ..) => Cover::Campus,
        ("marketplace" | "fuel" | "bus_station", ..) => Cover::Parking,
        (_, "pitch" | "playground", ..) => if hard { Cover::Plaza } else { Cover::Lawn },
        (_, "golf_course" | "garden", ..) => Cover::Lawn,
        (_, "park" | "dog_park" | "common", ..) => Cover::Park,
        (_, "nature_reserve", ..) => Cover::Land,
        (_, _, "residential", _) => Cover::Homes,
        (_, _, "commercial" | "retail", _) => Cover::Shops,
        (_, _, "industrial" | "railway" | "port" | "depot", _) => Cover::Works,
        (_, _, "grass" | "village_green" | "recreation_ground", _) => Cover::Lawn,
        (_, _, "cemetery", _) => Cover::Park,
        (_, _, "forest" | "meadow" | "farmland" | "orchard" | "vineyard" | "greenfield" | "quarry" | "landfill" | "construction" | "brownfield" | "salt_pond" | "military", _) => Cover::Land,
        (.., "wood" | "scrub" | "grassland" | "heath" | "wetland" | "beach" | "sand" | "bare_rock" | "scree" | "cliff" | "water" | "bay" | "mud") => Cover::Land,
        _ if tag("place") == "square" || (tag("area") == "yes" && matches!(tag("highway"), "pedestrian" | "footway")) => Cover::Plaza,
        _ if tag("aeroway") == "apron" && !soft(tag("surface")) => if tag("surface") == "concrete" { Cover::Plaza } else { Cover::Parking },
        _ if tag("aeroway") == "aerodrome" => Cover::Land,
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ground {
    pub cover: Cover,
    /// Its outlines, outer and inner alike, each ending where it began.
    pub rings: Vec<Vec<Point>>,
    pub bounds: Bounds,
    /// Square degrees, of its bounds: a smaller area lies on a larger.
    pub size: f64,
}

impl Ground {
    fn new(cover: Cover, rings: Vec<Vec<Point>>) -> Ground {
        let bounds = rings.iter().flatten().fold([90f64, 180f64, -90f64, -180f64], |[s, w, n, e], &(lat, lon)| {
            [s.min(lat), w.min(lon), n.max(lat), e.max(lon)]
        });
        Ground { cover, rings, bounds, size: (bounds[2] - bounds[0]) * (bounds[3] - bounds[1]) }
    }
}

/// A straight piece of a road.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    /// Half the paved width, m.
    pub half: f64,
    /// Whether a pavement for people on foot runs along it.
    pub walks: bool,
    pub ends: [Point; 2],
}

impl Piece {
    /// Its box, `margin` metres wider than the road.
    pub fn bounds(&self, margin: f64) -> Bounds {
        let [a, b] = self.ends;
        let (north, east) = metres_per_degree(a.0);
        let (y, x) = ((self.half + margin) / north, (self.half + margin) / east);
        [a.0.min(b.0) - y, a.1.min(b.1) - x, a.0.max(b.0) + y, a.1.max(b.1) + x]
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Map {
    pub areas: Vec<Ground>,
    pub roads: Vec<Piece>,
}

pub fn reach([s, w, n, e]: Bounds, [south, west, north, east]: Bounds) -> bool {
    s <= north && n >= south && w <= east && e >= west
}

/// The areas and roads of an OpenStreetMap file that reach `within`.
/// `jurisdiction` is whose rules give a road's width where the map does
/// not.
pub fn read(map: &mapfile::Map, within: Bounds, jurisdiction: Jurisdiction) -> Result<Map, String> {
    let areas = map_areas::read(map, |tags| cover_of(tags).map(|cover| cover as u8))?
        .into_iter()
        .map(|area| Ground::new(COVERS[area.class as usize], area.lines))
        .filter(|area| reach(area.bounds, within))
        .collect();
    laps::lap("ground: areas");
    let mut nodes: Vec<(i64, Point)> = map.gather(mapfile::NODES, |element, out| {
        let mut keep = |id, lat, lon| {
            if reach([lat, lon, lat, lon], within) {
                out.push((id, (lat, lon)));
            }
        };
        match element {
            Element::Node(n) => keep(n.id(), n.lat(), n.lon()),
            Element::DenseNode(n) => keep(n.id(), n.lat(), n.lon()),
            _ => (),
        }
    })?;
    if !nodes.is_sorted_by_key(|node| node.0) {
        laps::parallel::sort_by(&mut nodes, |a, b| a.0.cmp(&b.0));
    }
    let place = |id: i64| nodes.binary_search_by_key(&id, |node| node.0).ok().map(|n| nodes[n].1);
    let roads = map.gather(mapfile::WAYS, |element, out| {
        let Element::Way(way) = element else { return };
        let tag = |key: &str| way.tags().find(|&(k, _)| k == key).map(|(_, v)| v);
        let (half, walks) = if matches!(tag("aeroway"), Some("taxiway" | "taxilane")) && !soft(tag("surface").unwrap_or("")) {
            (tag("width").and_then(|w| w.parse().ok()).filter(|w| (3.0..80.0).contains(w)).unwrap_or(TAXIWAY) * 0.5, false)
        } else {
            let Ok(Some(road)) = rules::describe(&tag, jurisdiction) else { return };
            (road.width * 0.5, walks(road.class))
        };
        let points: Vec<Option<Point>> = way.refs().map(place).collect();
        out.extend(points.windows(2).filter_map(|pair| {
            Some(Piece { half, walks, ends: [pair[0]?, pair[1]?] })
        }));
    })?;
    laps::lap("ground: roads");
    Ok(Map { areas, roads })
}

/// Whether people walk beside a road of this class in a town.
fn walks(class: Class) -> bool {
    !class.is_railway() && !matches!(class, Class::Motorway | Class::Ramp)
}

/// Degrees around `block` that what is painted in it can depend on.
pub fn padded(block: TileId, pad: f64) -> Bounds {
    [block.south() - pad, block.west() - pad, block.south() + block.size() + pad, block.west() + block.size() + pad]
}

impl Map {
    /// What of it reaches `within`.
    pub fn share(&self, within: Bounds) -> Map {
        Map {
            areas: self.areas.iter().filter(|a| reach(a.bounds, within)).cloned().collect(),
            roads: self.roads.iter().filter(|r| reach(r.bounds(0.0), within)).copied().collect(),
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut words: Vec<i32> = Vec::new();
        let point = |(lat, lon): Point| [lat, lon].map(|v| (v * 1e7).round() as i32);
        words.push(self.areas.len() as i32);
        for area in &self.areas {
            words.extend([area.cover as i32, area.rings.len() as i32]);
            for ring in &area.rings {
                words.push(ring.len() as i32);
                words.extend(ring.iter().flat_map(|&p| point(p)));
            }
        }
        words.push(self.roads.len() as i32);
        for road in &self.roads {
            words.extend([(road.half * 1000.0).round() as i32, road.walks as i32]);
            words.extend(road.ends.iter().flat_map(|&p| point(p)));
        }
        words.into_iter().flat_map(i32::to_le_bytes).collect()
    }

    pub fn decode(bytes: &[u8]) -> Result<Map, String> {
        let mut words = bytes.chunks_exact(4).map(|w| i32::from_le_bytes([w[0], w[1], w[2], w[3]]));
        let mut next = || words.next().ok_or("the map's file ends early".to_string());
        let mut areas = Vec::new();
        for _ in 0..next()? {
            let cover = *COVERS.get(next()? as usize).ok_or("no such cover")?;
            let rings = (0..next()?)
                .map(|_| (0..next()?).map(|_| Ok((next()? as f64 / 1e7, next()? as f64 / 1e7))).collect())
                .collect::<Result<Vec<Vec<Point>>, String>>()?;
            areas.push(Ground::new(cover, rings));
        }
        let mut roads = Vec::new();
        for _ in 0..next()? {
            let (half, walks) = (next()? as f64 / 1000.0, next()? != 0);
            let mut point = || Ok::<_, String>((next()? as f64 / 1e7, next()? as f64 / 1e7));
            roads.push(Piece { half, walks, ends: [point()?, point()?] });
        }
        Ok(Map { areas, roads })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_comes_back_from_its_file() {
        let ring = vec![(37.75, -122.5), (37.76, -122.5), (37.76, -122.49), (37.75, -122.5)];
        let map = Map {
            areas: vec![Ground::new(Cover::Parking, vec![ring.clone(), ring])],
            roads: vec![Piece { half: 6.1, walks: true, ends: [(37.7, -122.4), (-33.9, 151.2)] }],
        };
        let bytes = map.encode();
        assert_eq!(Map::decode(&bytes), Ok(map));
        assert!(Map::decode(&bytes[..bytes.len() - 4]).is_err());
    }

    #[test]
    fn tags_say_the_cover() {
        let of = |tags: &[(&'static str, &'static str)]| cover_of(tags.iter().copied());
        assert_eq!(of(&[("amenity", "parking")]), Some(Cover::Parking));
        assert_eq!(of(&[("amenity", "parking"), ("parking", "underground")]), None);
        assert_eq!(of(&[("amenity", "parking"), ("building", "yes")]), None);
        assert_eq!(of(&[("leisure", "pitch"), ("sport", "tennis")]), Some(Cover::Plaza));
        assert_eq!(of(&[("aeroway", "apron")]), Some(Cover::Parking));
        assert_eq!(of(&[("aeroway", "apron"), ("surface", "grass")]), None);
        assert_eq!(of(&[("leisure", "pitch"), ("sport", "soccer")]), Some(Cover::Lawn));
        assert_eq!(of(&[("highway", "residential")]), None);
    }
}
