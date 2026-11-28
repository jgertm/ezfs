//! Cuts a place out of an OpenStreetMap file, and counts what a region
//! has mapped that could be a landmark.

use laps::ids::IdSet;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use landmark::osm::{ATTRIBUTION, Bounds, Extract, Kind, Member, Node, Relation, Tags, Way};
use osmpbf::{Element, RelMemberType};
use serde::Serialize;

fn merge<T>(mut a: Vec<T>, mut b: Vec<T>) -> Vec<T> {
    a.append(&mut b);
    a
}

fn tags<'a>(tags: impl Iterator<Item = (&'a str, &'a str)>) -> Tags {
    tags.map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

/// Everything mapped in `bounds`: `landmark::osm` says what that is.
/// Reads the file three times, because it holds nodes before the ways
/// that use them and ways before the relations that use those.
pub fn extract(path: &Path, bounds: Bounds) -> Result<Extract, String> {
    // The nodes in the box.
    let inside: IdSet = mapfile::gather(path, |element, out| out.extend((|element| match element {
                Element::Node(n) if bounds.contains(n.lat(), n.lon()) => vec![n.id()],
                Element::DenseNode(n) if bounds.contains(n.lat(), n.lon()) => vec![n.id()],
                _ => Vec::new(),
            })(element)))?
        .into_iter()
        .collect();

    // The ways through them, and the relations of either.
    let mut ways: Vec<Way> = mapfile::gather(path, |element, out| out.extend((|element| match element {
                Element::Way(w) if w.refs().any(|id| inside.contains(&id)) => vec![Way {
                    id: w.id(),
                    nodes: w.refs().collect(),
                    tags: tags(w.tags()),
                }],
                _ => Vec::new(),
            })(element)))?;
    ways.sort_by_key(|w| w.id);
    let way_ids: IdSet = ways.iter().map(|w| w.id).collect();
    let wanted: IdSet = ways.iter().flat_map(|w| w.nodes.iter().copied()).collect();

    let (mut nodes, mut relations) = mapfile::fold(
        path,
        || (Vec::new(), Vec::new()),
        |element, held: &mut (Vec<Node>, Vec<Relation>)| {
            let (mut nodes, mut relations): (Vec<Node>, Vec<Relation>) = (|element| {
                let node = |id, lat, lon, tags: Tags| {
                    ((inside.contains(&id) && !tags.is_empty()) || wanted.contains(&id))
                        .then(|| Node { id, lat, lon, tags })
                };
                match element {
                    Element::Node(n) => (node(n.id(), n.lat(), n.lon(), tags(n.tags())).into_iter().collect(), Vec::new()),
                    Element::DenseNode(n) => {
                        (node(n.id(), n.lat(), n.lon(), tags(n.tags())).into_iter().collect(), Vec::new())
                    }
                    Element::Relation(r) => {
                        let members: Vec<Member> = r
                            .members()
                            .map(|m| Member {
                                kind: match m.member_type {
                                    RelMemberType::Node => Kind::Node,
                                    RelMemberType::Way => Kind::Way,
                                    RelMemberType::Relation => Kind::Relation,
                                },
                                id: m.member_id,
                                role: m.role().unwrap_or_default().to_string(),
                            })
                            .collect();
                        let ours = members.iter().any(|m| match m.kind {
                            Kind::Node => inside.contains(&m.id),
                            Kind::Way => way_ids.contains(&m.id),
                            Kind::Relation => false,
                        });
                        let relation = ours.then(|| Relation { id: r.id(), members, tags: tags(r.tags()) });
                        (Vec::new(), relation.into_iter().collect())
                    }
                    Element::Way(_) => (Vec::new(), Vec::new()),
                }
            })(element);
            held.0.append(&mut nodes);
            held.1.append(&mut relations);
        },
        |a, b| (merge(a.0, b.0), merge(a.1, b.1)),
    )?;
    nodes.sort_by_key(|n| n.id);
    relations.sort_by_key(|r| r.id);

    Ok(Extract {
        attribution: ATTRIBUTION.to_string(),
        snapshot: mapfile::snapshot_date(path)?,
        bounds,
        nodes,
        ways,
        relations,
    })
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
const KEYS: [&str; 12] = [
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
