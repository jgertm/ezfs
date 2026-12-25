//! What a map has about an airport's stands, in a plan's coordinates: the
//! lead-in lines (`aeroway=parking_position` ways), each with its nose's
//! end last, and the buildings and the jet bridges in front of them.

use glam::DVec2;

use crate::osm::{Extract, Kind, Tags, Way};

/// How far a lead-in line's end is from a building or a jet bridge where
/// the airliner faces it, m: a choice. Farther off, the line's direction
/// in the map says which end is the nose's.
pub const FACING: f64 = 80.0;

/// The painted line that an aircraft's nose wheel follows to its stop.
#[derive(Clone, Debug)]
pub struct LeadIn {
    pub way: i64,
    /// The stand's, where the map has it: `ref`.
    pub name: Option<String>,
    /// The nose's end is the last.
    pub line: Vec<DVec2>,
}

/// What stands about an airport's stands.
pub struct Around {
    pub buildings: Vec<Vec<DVec2>>,
    /// The line of each jet bridge (`aeroway=jet_bridge`), as mapped.
    pub bridges: Vec<(i64, Vec<DVec2>)>,
}

/// How far a place is from the line from `a` to `b`.
pub fn segment(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let d = b - a;
    let t = if d.length_squared() > 0.0 { ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + d * t)
}

/// Whether a way has one of a key's values.
pub fn tagged(way: &Way, key: &str, values: &[&str]) -> bool {
    way.tags.get(key).is_some_and(|v| values.contains(&v.as_str()))
}

fn is_building(tags: &Tags) -> bool {
    tags.get("building").is_some_and(|b| b != "no") || tags.get("aeroway").is_some_and(|a| a == "terminal" || a == "hangar")
}

/// A way in the plan, `flat` taking a latitude and a longitude, degrees.
pub fn line(map: &Extract, way: &Way, flat: &impl Fn(f64, f64) -> DVec2) -> Option<Vec<DVec2>> {
    Some(map.line(way)?.into_iter().map(|(lat, lon)| flat(lat, lon)).collect())
}

impl Around {
    pub fn of(map: &Extract, flat: &impl Fn(f64, f64) -> DVec2) -> Around {
        let outers = map
            .relations
            .iter()
            .filter(|r| is_building(&r.tags))
            .flat_map(|r| &r.members)
            .filter(|m| m.kind == Kind::Way && m.role != "inner")
            .filter_map(|m| map.way(m.id));
        let bridge = |way: &&Way| tagged(way, "aeroway", &["jet_bridge"]);
        Around {
            buildings: map.ways.iter().filter(|w| is_building(&w.tags) && !bridge(w)).chain(outers).filter_map(|w| line(map, w, flat)).filter(|l| l.len() > 2).collect(),
            bridges: map.ways.iter().filter(bridge).filter_map(|w| Some((w.id, line(map, w, flat)?))).filter(|(_, l)| l.len() > 1).collect(),
        }
    }

    /// How far a place is from the nearest wall.
    pub fn wall(&self, p: DVec2) -> f64 {
        self.buildings.iter().flat_map(|b| (0..b.len()).map(move |n| segment(p, b[n], b[(n + 1) % b.len()]))).fold(f64::INFINITY, f64::min)
    }

    /// How far a place is from the nearest building or jet bridge.
    pub fn front(&self, p: DVec2) -> f64 {
        self.bridges.iter().flat_map(|(_, l)| l.windows(2)).map(|s| segment(p, s[0], s[1])).fold(self.wall(p), f64::min)
    }

    /// The map's lead-in lines. The nose's end is the one nearer to what
    /// stands there; far from everything, the map's last.
    pub fn lead_ins(&self, map: &Extract, flat: &impl Fn(f64, f64) -> DVec2) -> Vec<LeadIn> {
        map.ways
            .iter()
            .filter(|w| tagged(w, "aeroway", &["parking_position"]))
            .filter_map(|way| {
                let mut line = line(map, way, flat)?;
                if line.len() < 2 || line[0] == line[line.len() - 1] {
                    return None;
                }
                let (first, last) = (self.front(line[0]), self.front(line[line.len() - 1]));
                if first < last && first < FACING {
                    line.reverse();
                }
                Some(LeadIn { way: way.id, name: way.tags.get("ref").cloned(), line })
            })
            .collect()
    }
}
