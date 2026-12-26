//! Cuts a place out of an OpenStreetMap file, and counts what a region
//! has mapped that could be a landmark.

use laps::ids::IdSet;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use landmark::osm::{ATTRIBUTION, Bounds, Extract, Kind, Member, Node, Relation, Tags, Way};
use osmpbf::{Element, RelMemberType};
use serde::Serialize;

fn tags<'a>(tags: impl Iterator<Item = (&'a str, &'a str)>) -> Tags {
    tags.map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

/// How far beside an airfield its map goes, degrees of latitude: 200 m,
/// for the buildings about its aprons.
const BESIDE: f64 = 0.0018;

/// The map about each airfield of a region: each place that has a runway,
/// a taxiway, an apron or a stand, with what is near it. Those whose boxes
/// meet are one.
pub fn airfields(path: &Path, region: Bounds) -> Result<Vec<Extract>, String> {
    let map = mapfile::Map::open(path)?;
    let ways = map.gather(mapfile::WAYS, |element, found: &mut Vec<Vec<i64>>| {
        if let Element::Way(way) = element
            && way.tags().any(|(k, v)| k == "aeroway" && ["apron", "parking_position", "runway", "taxilane", "taxiway"].contains(&v))
        {
            found.push(way.refs().collect());
        }
    })?;
    let mut wanted = IdSet::default();
    wanted.extend(ways.iter().flatten().copied());
    let places: laps::ids::IdMap<(f64, f64)> = map
        .gather(mapfile::NODES, |element, found| match element {
            Element::DenseNode(n) if wanted.contains(&n.id()) => found.push((n.id(), (n.lat(), n.lon()))),
            Element::Node(n) if wanted.contains(&n.id()) => found.push((n.id(), (n.lat(), n.lon()))),
            _ => {}
        })?
        .into_iter()
        .collect();
    laps::lap("find the airfields");
    let mut boxes: Vec<Bounds> = Vec::new();
    for way in &ways {
        let corners: Vec<(f64, f64)> = way.iter().filter_map(|id| places.get(id).copied()).collect();
        if !corners.iter().any(|&(lat, lon)| region.contains(lat, lon)) {
            continue;
        }
        let across = BESIDE / corners[0].0.to_radians().cos();
        let empty = Bounds { south: f64::INFINITY, west: f64::INFINITY, north: f64::NEG_INFINITY, east: f64::NEG_INFINITY };
        let mut held = corners.iter().fold(empty, |b, &(lat, lon)| Bounds { south: b.south.min(lat - BESIDE), west: b.west.min(lon - across), north: b.north.max(lat + BESIDE), east: b.east.max(lon + across) });
        while let Some(n) = boxes.iter().position(|b| b.south <= held.north && held.south <= b.north && b.west <= held.east && held.west <= b.east) {
            let b = boxes.swap_remove(n);
            held = Bounds { south: b.south.min(held.south), west: b.west.min(held.west), north: b.north.max(held.north), east: b.east.max(held.east) };
        }
        boxes.push(held);
    }
    boxes.sort_by(|a, b| (a.south, a.west).partial_cmp(&(b.south, b.west)).expect("finite"));
    drop(map);
    let mut extracts = extracts(path, &boxes)?;
    // A town beside an airfield is most of what is in its box.
    let kept = |tags: &Tags| ["aeroway", "barrier", "building", "highway", "landuse", "military"].iter().any(|key| tags.contains_key(*key));
    for e in &mut extracts {
        e.relations.retain(|r| kept(&r.tags));
        let members: IdSet = e.relations.iter().flat_map(|r| r.members.iter().map(|m| m.id)).collect();
        e.ways.retain(|w| kept(&w.tags) || members.contains(&w.id));
        let used: IdSet = e.ways.iter().flat_map(|w| w.nodes.iter().copied()).collect();
        e.nodes.retain(|n| used.contains(&n.id) || n.tags.contains_key("aeroway"));
    }
    Ok(extracts)
}

/// Inflate the regional PBF once. Keep the decoded blocks until the ways
/// identify all the nodes they need, including nodes outside every box.
/// A node or way can belong to several overlapping extracts.
pub fn extracts(path: &Path, boxes: &[Bounds]) -> Result<Vec<Extract>, String> {
    use laps::ids::IdMap;
    use osmpbf::{BlobDecode, BlobReader};
    let blobs = BlobReader::from_path(path)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let decoded = laps::parallel::map(&blobs, |_, b| {
        Ok::<_,String>(match b.decode().map_err(|e| e.to_string())? {
            BlobDecode::OsmHeader(h) => (h.osmosis_replication_timestamp(), None),
            BlobDecode::OsmData(block) => (None, Some(block)),
            _ => (None, None),
        })
    }).into_iter().collect::<Result<Vec<_>,_>>()?;
    drop(blobs);
    let timestamp=decoded.iter().find_map(|(stamp,_)| *stamp).ok_or("OSM header lacks snapshot time")?;
    let snapshot=civil::iso8601(timestamp);
    let blocks:Vec<_>=decoded.into_iter().filter_map(|(_,block)|block).collect();
    laps::lap("read and inflate regional OSM blocks");

    // Latitude bands avoid testing every box against every regional node.
    let band = |lat: f64| (lat * 16.).floor() as i32;
    let south = boxes
        .iter()
        .map(|b| band(b.south))
        .min()
        .ok_or("no boxes")?;
    let north = boxes.iter().map(|b| band(b.north)).max().unwrap();
    let mut bands = vec![Vec::new(); (north - south + 1) as usize];
    for (i, b) in boxes.iter().enumerate() {
        for y in band(b.south)..=band(b.north) {
            bands[(y - south) as usize].push(i);
        }
    }
    let mut inside = IdMap::<Vec<usize>>::default();
    for found in laps::parallel::map(&blocks, |_, block| {
        let mut found = Vec::new();
        let mut node = |id, lat, lon| {
            if let Some(indices) = bands.get((band(lat) - south) as usize) {
                for &i in indices {
                    if boxes[i].contains(lat, lon) {
                        found.push((id, i));
                    }
                }
            }
        };
        for g in block.groups() {
            for n in g.dense_nodes() {
                node(n.id(), n.lat(), n.lon());
            }
            for n in g.nodes() {
                node(n.id(), n.lat(), n.lon());
            }
        }
        found
    }) {
        for (id, i) in found {
            inside.entry(id).or_default().push(i);
        }
    }
    laps::lap("locate nodes in map boxes");
    let mut out: Vec<_> = boxes
        .iter()
        .map(|&bounds| Extract {
            attribution: ATTRIBUTION.into(),
            snapshot: snapshot.clone(),
            bounds,
            nodes: vec![],
            ways: vec![],
            relations: vec![],
        })
        .collect();
    let mut wanted = IdMap::<Vec<usize>>::default();
    let mut way_ids = IdMap::<Vec<usize>>::default();
    for found in laps::parallel::map(&blocks, |_, block| {
        let mut found = Vec::new();
        let mut owners = Vec::new();
        for g in block.groups() {
            for w in g.ways() {
                owners.clear();
                for id in w.refs() {
                    if let Some(indices) = inside.get(&id) {
                        for i in indices {
                            if !owners.contains(i) {
                                owners.push(*i);
                            }
                        }
                    }
                }
                if !owners.is_empty() {
                    found.push((
                        owners.clone(),
                        Way {
                            id: w.id(),
                            nodes: w.refs().collect(),
                            tags: tags(w.tags()),
                        },
                    ));
                }
            }
        }
        found
    }) {
        for (owners, w) in found {
            for &i in &owners {
                for n in &w.nodes {
                    let target = wanted.entry(*n).or_default();
                    if !target.contains(&i) {
                        target.push(i);
                    }
                }
                out[i].ways.push(w.clone());
            }
            way_ids.insert(w.id, owners);
        }
    }
    laps::lap("select complete ways for the extracts");
    for (nodes, relations) in laps::parallel::map(&blocks, |_, block| {
        let mut nodes = Vec::new();
        let mut relations = Vec::new();
        let mut node = |id, lat, lon, attrs: Tags| {
            let mut owners = wanted.get(&id).cloned().unwrap_or_default();
            if !attrs.is_empty() {
                if let Some(indices) = inside.get(&id) {
                    for &i in indices {
                        if !owners.contains(&i) {
                            owners.push(i);
                        }
                    }
                }
            }
            if !owners.is_empty() {
                nodes.push((
                    owners,
                    Node {
                        id,
                        lat,
                        lon,
                        tags: attrs,
                    },
                ));
            }
        };
        for g in block.groups() {
            for n in g.dense_nodes() {
                if wanted.contains_key(&n.id()) || inside.contains_key(&n.id()) {
                    node(n.id(), n.lat(), n.lon(), tags(n.tags()));
                }
            }
            for n in g.nodes() {
                if wanted.contains_key(&n.id()) || inside.contains_key(&n.id()) {
                    node(n.id(), n.lat(), n.lon(), tags(n.tags()));
                }
            }
            for r in g.relations() {
                let mut owners = Vec::new();
                for m in r.members() {
                    let indices = match m.member_type {
                        RelMemberType::Node => inside.get(&m.member_id),
                        RelMemberType::Way => way_ids.get(&m.member_id),
                        _ => None,
                    };
                    if let Some(indices) = indices {
                        for &i in indices {
                            if !owners.contains(&i) {
                                owners.push(i);
                            }
                        }
                    }
                }
                if !owners.is_empty() {
                    let members = r
                        .members()
                        .map(|m| Member {
                            kind: match m.member_type {
                                RelMemberType::Node => Kind::Node,
                                RelMemberType::Way => Kind::Way,
                                RelMemberType::Relation => Kind::Relation,
                            },
                            id: m.member_id,
                            role: m.role().unwrap_or_default().into(),
                        })
                        .collect();
                    relations.push((
                        owners,
                        Relation {
                            id: r.id(),
                            members,
                            tags: tags(r.tags()),
                        },
                    ));
                }
            }
        }
        (nodes, relations)
    }) {
        for (owners, n) in nodes {
            for i in owners {
                out[i].nodes.push(n.clone());
            }
        }
        for (owners, r) in relations {
            for i in owners {
                out[i].relations.push(r.clone());
            }
        }
    }
    for e in &mut out {
        e.nodes.sort_by_key(|n| n.id);
        e.ways.sort_by_key(|w| w.id);
        e.relations.sort_by_key(|r| r.id);
    }
    laps::lap("complete nodes and relations");
    Ok(out)
}

/// What a region has mapped that could be a landmark: how many nodes,
/// ways and relations carry each value of the tags below, and how many
/// of those also say how tall they are, or which thing in Wikidata
/// they are. `<name>.census.json`, written by `surveyor osm-census`; a
/// count of what there is to build from, not something the simulator
/// reads.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Census {
    pub attribution: String,
    pub snapshot: String,
    pub bounds: Option<Bounds>,
    /// By `key=value`. Values that are free text (a building's use, a
    /// tower's kind) are counted under `key=*` too.
    pub tags: BTreeMap<String, Count>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Count {
    pub nodes: u64,
    pub ways: u64,
    pub relations: u64,
    /// Of all of them, how many have a `height` or `ele` tag, or for
    /// buildings a number of levels.
    pub with_height: u64,
    /// How many are tied to Wikidata or Wikipedia.
    pub with_wikidata: u64,
}

impl std::ops::Add for Count {
    type Output = Count;
    fn add(self, o: Count) -> Count {
        Count {
            nodes: self.nodes + o.nodes,
            ways: self.ways + o.ways,
            relations: self.relations + o.relations,
            with_height: self.with_height + o.with_height,
            with_wikidata: self.with_wikidata + o.with_wikidata,
        }
    }
}

/// The keys whose values say what kind of structure something is.
const KEYS: [&str; 14] = [
    "amenity",
    "healthcare",
    "man_made",
    "bridge",
    "bridge:structure",
    "power",
    "building",
    "building:part",
    "aeroway",
    "historic",
    "tower:type",
    "seamark:type",
    "aerialway",
    "tourism",
];

/// The values of `power`, `aeroway` and `tourism` that are structures
/// one could see from the air; the other keys are counted whole.
fn counted(key: &str, value: &str) -> bool {
    match key {
        "amenity" | "healthcare" => value == "hospital",
        "power" => matches!(value, "tower" | "line" | "plant" | "substation" | "generator" | "portal"),
        "aeroway" => matches!(value, "runway" | "taxiway" | "terminal" | "hangar" | "helipad" | "aerodrome" | "apron"),
        "tourism" => matches!(value, "attraction" | "viewpoint" | "theme_park"),
        _ => value != "no",
    }
}

fn count<'a>(kind: Kind, tags: impl Iterator<Item = (&'a str, &'a str)>) -> BTreeMap<String, Count> {
    let tags: Vec<(&str, &str)> = tags.collect();
    let has = |keys: &[&str]| tags.iter().any(|(k, _)| keys.contains(k));
    let one = Count {
        nodes: u64::from(kind == Kind::Node),
        ways: u64::from(kind == Kind::Way),
        relations: u64::from(kind == Kind::Relation),
        with_height: u64::from(has(&["height", "ele", "building:levels", "min_height"])),
        with_wikidata: u64::from(has(&["wikidata", "wikipedia"])),
    };
    tags.iter()
        .filter(|(k, v)| KEYS.contains(k) && counted(k, v))
        .flat_map(|(k, v)| [format!("{k}={v}"), format!("{k}=*")])
        .map(|key| (key, one))
        .collect()
}

pub fn census(path: &Path, bounds: Option<Bounds>) -> Result<Census, String> {
    let within = |lat: f64, lon: f64| bounds.is_none_or(|b| b.contains(lat, lon));
    let add = |mut a: BTreeMap<String, Count>, b: BTreeMap<String, Count>| {
        for (key, n) in b {
            let entry = a.entry(key).or_default();
            *entry = *entry + n;
        }
        a
    };
    // A way is in the region if its first node is; a relation if its
    // first way or node is. So the nodes of the region first, then the
    // ways, as in `extract`.
    let ids = |keep: &(dyn Fn(&Element) -> Option<i64> + Sync)| -> Result<IdSet, String> {
        Ok(mapfile::gather(path, |e, out| out.extend(keep(&e)))?.into_iter().collect())
    };
    let nodes = ids(&|e| match e {
        Element::Node(n) if within(n.lat(), n.lon()) => Some(n.id()),
        Element::DenseNode(n) if within(n.lat(), n.lon()) => Some(n.id()),
        _ => None,
    })?;
    let ways = ids(&|e| match e {
        Element::Way(w) if w.refs().next().is_some_and(|id| nodes.contains(&id)) => Some(w.id()),
        _ => None,
    })?;
    let tags = mapfile::fold(
        path,
        BTreeMap::new,
        |element, held: &mut BTreeMap<String, Count>| {
            let counted: BTreeMap<String, Count> = (|element| match element {
                Element::Node(n) if nodes.contains(&n.id()) => count(Kind::Node, n.tags()),
                Element::DenseNode(n) if nodes.contains(&n.id()) => count(Kind::Node, n.tags()),
                Element::Way(w) if ways.contains(&w.id()) => count(Kind::Way, w.tags()),
                Element::Relation(r)
                    if r.members().next().is_some_and(|m| match m.member_type {
                        RelMemberType::Node => nodes.contains(&m.member_id),
                        RelMemberType::Way => ways.contains(&m.member_id),
                        RelMemberType::Relation => false,
                    }) =>
                {
                    count(Kind::Relation, r.tags())
                }
                _ => BTreeMap::new(),
            })(element);
            if !counted.is_empty() {
                *held = add(std::mem::take(held), counted);
            }
        },
        |a, b| add(a, b),
    )?;
    // Free-text values would make the file as long as the map: keep the
    // values that occur ten times, and every `key=*`.
    let common: BTreeSet<String> = tags
        .iter()
        .filter(|(key, n)| key.ends_with("=*") || n.nodes + n.ways + n.relations >= 10)
        .map(|(key, _)| key.clone())
        .collect();
    Ok(Census {
        attribution: ATTRIBUTION.to_string(),
        snapshot: mapfile::snapshot_date(path)?,
        bounds,
        tags: tags.into_iter().filter(|(key, _)| common.contains(key)).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tower_with_a_height_is_counted_under_its_kind_and_under_all() {
        let counts = count(Kind::Node, [("man_made", "tower"), ("height", "120"), ("power", "pole")].into_iter());
        let tower = Count { nodes: 1, with_height: 1, ..Count::default() };
        assert_eq!(counts.get("man_made=tower"), Some(&tower));
        assert_eq!(counts.get("man_made=*"), Some(&tower));
        assert_eq!(counts.len(), 2, "a pole is not a landmark: {counts:?}");
    }
}
