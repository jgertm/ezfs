//! A piece of OpenStreetMap: everything mapped in a box, with all its
//! tags. `<name>.osm.json`, written by `surveyor osm-extract`.
//!
//! The file is JSON, an `Extract`:
//!
//! ```json
//! {
//!   "attribution": "© OpenStreetMap contributors, ODbL 1.0, ...",
//!   "snapshot": "2026-01-01T21:21:13Z",
//!   "bounds": {"south": 37.48, "west": -122.16, "north": 37.53, "east": -122.08},
//!   "nodes": [{"id": 65396839, "lat": 37.4979363, "lon": -122.1300109, "tags": {}}],
//!   "ways": [{"id": 42127704, "nodes": [65396839], "tags": {"bridge": "yes"}}],
//!   "relations": [{"id": 1, "members": [{"kind": "way", "id": 42127704, "role": ""}], "tags": {}}]
//! }
//! ```
//!
//! - `nodes`: every node in the box that has tags, and every node of a
//!   way below, in the box or not. Sorted by id.
//! - `ways`: every way with a node in the box, whole. Sorted by id.
//! - `relations`: every relation with a node or way above as a member;
//!   members that are not in the file are listed all the same.
//! - `snapshot`: the time the OpenStreetMap file was cut, as it says
//!   itself.
//!
//! Positions are degrees in "WGS 84", which for OpenStreetMap means
//! whatever the mapper's GPS or aerial imagery was in: no epoch, and
//! good to a few metres at best. They are taken as this simulation's
//! WGS 84; there is nothing to convert. OpenStreetMap has no heights.
//!
//! The file is a database derived from OpenStreetMap, so it is under
//! the Open Database License, and says so in `attribution`. README,
//! "Landmarks", says what that asks for.

use std::{collections::BTreeMap, fs, path::Path};

use serde::{Deserialize, Serialize};

/// What must be said wherever OpenStreetMap's data, or anything made
/// from it, is shown. <https://www.openstreetmap.org/copyright>
pub const ATTRIBUTION: &str = "© OpenStreetMap contributors, Open Database License 1.0, \
                               https://www.openstreetmap.org/copyright";

pub type Tags = BTreeMap<String, String>;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    pub south: f64,
    pub west: f64,
    pub north: f64,
    pub east: f64,
}

impl Bounds {
    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        (self.south..=self.north).contains(&lat) && (self.west..=self.east).contains(&lon)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: i64,
    /// Degrees.
    pub lat: f64,
    pub lon: f64,
    pub tags: Tags,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Way {
    pub id: i64,
    /// The ids of its nodes, in order. A closed way ends on its first.
    pub nodes: Vec<i64>,
    pub tags: Tags,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Node,
    Way,
    Relation,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub kind: Kind,
    pub id: i64,
    pub role: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Relation {
    pub id: i64,
    pub members: Vec<Member>,
    pub tags: Tags,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Extract {
    pub attribution: String,
    pub snapshot: String,
    pub bounds: Bounds,
    pub nodes: Vec<Node>,
    pub ways: Vec<Way>,
    pub relations: Vec<Relation>,
}

impl Extract {
    pub fn from_json(json: &str) -> Result<Extract, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }

    pub fn read(path: &Path) -> Result<Extract, String> {
        let json = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Extract::from_json(&json).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The node of an id. Nodes are sorted by id.
    pub fn node(&self, id: i64) -> Option<&Node> {
        self.nodes.binary_search_by_key(&id, |n| n.id).ok().map(|i| &self.nodes[i])
    }

    /// The way of an id. Ways are sorted by id.
    pub fn way(&self, id: i64) -> Option<&Way> {
        self.ways.binary_search_by_key(&id, |w| w.id).ok().map(|i| &self.ways[i])
    }

    /// Where a way goes: the latitude and longitude of each of its
    /// nodes, degrees. `None` if a node is missing from the file.
    pub fn line(&self, way: &Way) -> Option<Vec<(f64, f64)>> {
        way.nodes.iter().map(|&id| self.node(id).map(|n| (n.lat, n.lon))).collect()
    }

    /// The corners of the closed way of an id, degrees, each once.
    pub fn outline(&self, id: i64) -> Result<Vec<(f64, f64)>, String> {
        let mut corners = self.way(id).and_then(|w| self.line(w)).ok_or_else(|| format!("way {id} or a node of it is not in the map"))?;
        if corners.len() < 4 || corners.pop() != corners.first().copied() {
            return Err(format!("way {id} is not a closed outline"));
        }
        Ok(corners)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nodes_and_ways_are_found_by_id() {
        let node = |id, lat| Node { id, lat, lon: 1.0, tags: Tags::new() };
        let extract = Extract {
            attribution: ATTRIBUTION.into(),
            snapshot: String::new(),
            bounds: Bounds { south: 0.0, west: 0.0, north: 2.0, east: 2.0 },
            nodes: vec![node(3, 0.5), node(7, 1.5)],
            ways: vec![Way { id: 4, nodes: vec![7, 3], tags: Tags::new() }],
            relations: Vec::new(),
        };
        let extract = Extract::from_json(&serde_json::to_string(&extract).unwrap()).unwrap();
        let way = extract.way(4).unwrap();
        assert_eq!(extract.line(way), Some(vec![(1.5, 1.0), (0.5, 1.0)]));
        assert!(extract.node(5).is_none() && extract.way(3).is_none());
        assert!(extract.bounds.contains(1.0, 1.0) && !extract.bounds.contains(3.0, 1.0));
    }
}
