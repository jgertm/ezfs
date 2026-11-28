//! Reads the roads and railways out of an OpenStreetMap file.

use std::collections::BTreeMap;
use std::path::Path;

use osmpbf::{BlobDecode, BlobReader, Element};
use road::Jurisdiction;
use road::rules::{self, Described, Omitted};

use crate::network::Region;

fn describe(path: &Path, e: impl std::fmt::Display) -> String {
    format!("{}: {e}", path.display())
}

/// A way that is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    pub id: i64,
    pub described: Described,
    /// Its nodes' ids and their latitudes and longitudes, degrees, in
    /// the direction of its traffic if it is one-way.
    pub nodes: Vec<i64>,
    pub points: Vec<(f64, f64)>,
    /// `network::chain`.
    pub chain: u32,
}

/// What the file had.
#[derive(Clone, Debug, Default)]
pub struct Counts {
    /// Ways of a drawn class left out, by why, and their length, m:
    /// those with a node in the region's blocks.
    pub omitted: BTreeMap<Omitted, (u64, f64)>,
    /// Ways taken up again where a landmark's deck ends: `network::join`.
    pub landmark_ways: usize,
    /// Pieces of bridge ways drawn on the ground off the decks made of
    /// the map's bridges, and how many decks there are: `network::carry`.
    pub bridge_ways: usize,
    pub decks: usize,
}

/// A way as the first pass keeps it.
struct Raw {
    id: i64,
    nodes: Vec<i64>,
    described: Result<Described, Omitted>,
    /// A bridge as it would be on the ground.
    span: Option<Described>,
}

/// When the file was cut, as its header says: seconds since 1970.
pub fn snapshot(path: &Path) -> Result<i64, String> {
    let blobs = BlobReader::from_path(path).map_err(|e| describe(path, e))?;
    for blob in blobs {
        let blob = blob.map_err(|e| describe(path, e))?;
        if let BlobDecode::OsmHeader(header) = blob.decode().map_err(|e| describe(path, e))? {
            return header.osmosis_replication_timestamp().ok_or_else(|| describe(path, "its header has no timestamp"));
        }
    }
    Err(describe(path, "no header"))
}

/// Metres along a line of latitudes and longitudes, on the ellipsoid.
pub fn length(points: &[(f64, f64)]) -> f64 {
    points
        .windows(2)
        .map(|pair| {
            let metres = road::tile::metres_per_degree((pair[0].0 + pair[1].0) / 2.0);
            ((pair[1].1 - pair[0].1) * metres[0]).hypot((pair[1].0 - pair[0].0) * metres[1])
        })
        .sum()
}

/// The ways of the file that are drawn somewhere in the region, the
/// bridges among its ways as they would lie on the ground (which
/// `network::join` takes up where a landmark's deck ends), and counts.
/// Reads the file twice: it holds nodes before the ways that use them.
pub fn ways(path: &Path, jurisdiction: Jurisdiction, region: &Region) -> Result<(Vec<Way>, Vec<Way>, Counts), String> {
    let raw: Vec<Raw> = mapfile::gather(path, |element, out| out.extend((|element| {
                let Element::Way(way) = element else { return Vec::new() };
                let tags: Vec<(&str, &str)> = way.tags().collect();
                let tag = |key: &str| tags.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
                let described = match rules::describe(&tag, jurisdiction) {
                    Ok(None) => return Vec::new(),
                    Ok(Some(described)) => Ok(described),
                    Err(why) => Err(why),
                };
                let span = (described == Err(Omitted::Bridge))
                    .then(|| rules::describe(&|key| if key == "bridge" { None } else { tag(key) }, jurisdiction).ok().flatten())
                    .flatten();
                vec![Raw { id: way.id(), nodes: way.refs().collect(), described, span }]
            })(element)))?;

    // The file's blocks are read on threads and come back in any order:
    // in the order of the ways' ids, so that sums over them (the
    // lengths the report gives) are the same from run to run.
    let mut raw = raw;
    raw.sort_by_key(|way| way.id);
    let mut wanted: Vec<i64> = raw.iter().flat_map(|way| way.nodes.iter().copied()).collect();
    wanted.sort_unstable();
    wanted.dedup();
    let mut places: Vec<(i64, f64, f64)> = mapfile::gather(path, |element, out| out.extend((|element| {
                let (id, lat, lon) = match element {
                    Element::Node(n) => (n.id(), n.lat(), n.lon()),
                    Element::DenseNode(n) => (n.id(), n.lat(), n.lon()),
                    _ => return Vec::new(),
                };
                if wanted.binary_search(&id).is_ok() { vec![(id, lat, lon)] } else { Vec::new() }
            })(element)))?;
    places.sort_unstable_by_key(|place| place.0);
    drop(wanted);
    let place = |id: i64| places.binary_search_by_key(&id, |p| p.0).ok().map(|n| (places[n].1, places[n].2));

    let mut counts = Counts::default();
    let (mut ways, mut spans) = (Vec::new(), Vec::new());
    // Where each way's nodes are, looked up among tens of millions: on
    // every core.
    // A regional file's ways may run out of it: such a way is cut
    // short at the last node the file has.
    let located: Vec<(Vec<i64>, Vec<(f64, f64)>)> = laps::parallel::map(&raw, |_, way| way.nodes.iter().filter_map(|&id| Some((id, place(id)?))).unzip());
    for (way, (nodes, mut points)) in raw.into_iter().zip(located) {
        if points.len() < 2 {
            continue;
        }
        let mut nodes = nodes;
        let make = |described: Described, mut nodes: Vec<i64>, mut points: Vec<(f64, f64)>| {
            if described.reversed {
                nodes.reverse();
                points.reverse();
            }
            Way { id: way.id, described, nodes, points, chain: 0 }
        };
        match way.described {
            Ok(described) => {
                if region.holds(&points, described.min_level) {
                    ways.push(make(described, std::mem::take(&mut nodes), std::mem::take(&mut points)));
                }
            }
            Err(why) => {
                if region.in_blocks(points[0]) {
                    let entry = counts.omitted.entry(why).or_default();
                    entry.0 += 1;
                    entry.1 += length(&points);
                }
                if let Some(described) = way.span {
                    spans.push(make(described, nodes, points));
                }
            }
        }
    }
    ways.sort_by_key(|way| way.id);
    spans.sort_by_key(|way| way.id);
    Ok((ways, spans, counts))
}
