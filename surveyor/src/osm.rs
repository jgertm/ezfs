//! Cuts a place out of an OpenStreetMap file, and counts what a region
//! has mapped that could be a landmark.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use landmark::osm::{ATTRIBUTION, Bounds, Extract, Kind, Member, Node, Relation, Tags, Way};
use osmpbf::{BlobDecode, BlobReader, Element, ElementReader, RelMemberType};
use serde::Serialize;

fn describe(path: &Path, e: impl std::fmt::Display) -> String {
    format!("{}: {e}", path.display())
}

fn merge<T>(mut a: Vec<T>, mut b: Vec<T>) -> Vec<T> {
    a.append(&mut b);
    a
}

fn tags<'a>(tags: impl Iterator<Item = (&'a str, &'a str)>) -> Tags {
    tags.map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

/// When the file was cut, as its header says: seconds since 1970, as
/// `2026-01-01T21:21:13Z`.
pub fn snapshot(path: &Path) -> Result<String, String> {
    let blobs = BlobReader::from_path(path).map_err(|e| describe(path, e))?;
    for blob in blobs {
        let blob = blob.map_err(|e| describe(path, e))?;
        if let BlobDecode::OsmHeader(header) = blob.decode().map_err(|e| describe(path, e))? {
            let seconds = header
                .osmosis_replication_timestamp()
                .ok_or_else(|| describe(path, "its header has no timestamp"))?;
            return Ok(iso8601(seconds));
        }
    }
    Err(describe(path, "no header"))
}

/// Seconds since 1970 as a date and time, UTC. The civil-from-days
/// algorithm of Howard Hinnant, "chrono-Compatible Low-Level Date
/// Algorithms", <https://howardhinnant.github.io/date_algorithms.html>.
fn iso8601(seconds: i64) -> String {
    let (days, second) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        second / 3600,
        second / 60 % 60,
        second % 60
    )
}

/// Everything mapped in `bounds`: `landmark::osm` says what that is.
/// Reads the file three times, because it holds nodes before the ways
/// that use them and ways before the relations that use those.
pub fn extract(path: &Path, bounds: Bounds) -> Result<Extract, String> {
    let read = || ElementReader::from_path(path).map_err(|e| describe(path, e));
    // The nodes in the box.
    let inside: HashSet<i64> = read()?
        .par_map_reduce(
            |element| match element {
                Element::Node(n) if bounds.contains(n.lat(), n.lon()) => vec![n.id()],
                Element::DenseNode(n) if bounds.contains(n.lat(), n.lon()) => vec![n.id()],
                _ => Vec::new(),
            },
            Vec::new,
            merge,
        )
        .map_err(|e| describe(path, e))?
        .into_iter()
        .collect();

    // The ways through them, and the relations of either.
    let mut ways: Vec<Way> = read()?
        .par_map_reduce(
            |element| match element {
                Element::Way(w) if w.refs().any(|id| inside.contains(&id)) => vec![Way {
                    id: w.id(),
                    nodes: w.refs().collect(),
                    tags: tags(w.tags()),
                }],
                _ => Vec::new(),
            },
            Vec::new,
            merge,
        )
        .map_err(|e| describe(path, e))?;
    ways.sort_by_key(|w| w.id);
    let way_ids: HashSet<i64> = ways.iter().map(|w| w.id).collect();
    let wanted: HashSet<i64> = ways.iter().flat_map(|w| w.nodes.iter().copied()).collect();

    let (mut nodes, mut relations) = read()?
        .par_map_reduce(
            |element| {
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
            },
            || (Vec::new(), Vec::new()),
            |a: (Vec<Node>, Vec<Relation>), b| (merge(a.0, b.0), merge(a.1, b.1)),
        )
        .map_err(|e| describe(path, e))?;
    nodes.sort_by_key(|n| n.id);
    relations.sort_by_key(|r| r.id);

    Ok(Extract {
        attribution: ATTRIBUTION.to_string(),
        snapshot: snapshot(path)?,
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
    let read = || ElementReader::from_path(path).map_err(|e| describe(path, e));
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
    let ids = |keep: &(dyn Fn(&Element) -> Option<i64> + Sync)| -> Result<HashSet<i64>, String> {
        Ok(read()?
            .par_map_reduce(|e| keep(&e).into_iter().collect::<Vec<i64>>(), Vec::new, merge)
            .map_err(|e| describe(path, e))?
            .into_iter()
            .collect())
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
    let tags = read()?
        .par_map_reduce(
            |element| match element {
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
            },
            BTreeMap::new,
            add,
        )
        .map_err(|e| describe(path, e))?;
    // Free-text values would make the file as long as the map: keep the
    // values that occur ten times, and every `key=*`.
    let common: BTreeSet<String> = tags
        .iter()
        .filter(|(key, n)| key.ends_with("=*") || n.nodes + n.ways + n.relations >= 10)
        .map(|(key, _)| key.clone())
        .collect();
    Ok(Census {
        attribution: ATTRIBUTION.to_string(),
        snapshot: snapshot(path)?,
        bounds,
        tags: tags.into_iter().filter(|(key, _)| common.contains(key)).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seconds_become_dates() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(iso8601(1_767_302_473), "2026-01-01T21:21:13Z");
        assert_eq!(iso8601(-1), "1969-12-31T23:59:59Z");
    }

    #[test]
    fn a_tower_with_a_height_is_counted_under_its_kind_and_under_all() {
        let counts = count(Kind::Node, [("man_made", "tower"), ("height", "120"), ("power", "pole")].into_iter());
        let tower = Count { nodes: 1, with_height: 1, ..Count::default() };
        assert_eq!(counts.get("man_made=tower"), Some(&tower));
        assert_eq!(counts.get("man_made=*"), Some(&tower));
        assert_eq!(counts.len(), 2, "a pole is not a landmark: {counts:?}");
    }
}
