//! Reads the roads and railways out of an OpenStreetMap file.

use std::collections::BTreeMap;
use std::path::Path;

use osmpbf::Element;
use road::Jurisdiction;
use road::rules::{self, Described, Omitted};

use crate::network::Region;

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
    /// Whether it is lit by street lights: `land`.
    pub lit: bool,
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

/// A closed outline of the land the light is made from (`land`): what
/// it is, and its points, latitude and longitude, degrees.
pub struct Outline {
    pub source: crate::land::Source,
    pub points: Vec<(f64, f64)>,
}

/// What the first pass keeps of a way: a road, or an outline of the
/// land, or both.
enum Taken {
    Road(Raw),
    Outline(crate::land::Source, Vec<i64>),
}

/// The ids of lists of them, sorted and each once: tens of millions, so
/// on every core, each a share of the lists cut into ranges of ids, and
/// then each range sorted.
fn sorted(lists: &[&[i64]]) -> Vec<i64> {
    const RANGES: usize = 256;
    let shares: Vec<&[&[i64]]> = lists.chunks(lists.len().div_ceil(64).max(1)).collect();
    let bounds = laps::parallel::map(&shares, |_, share| share.iter().flat_map(|list| list.iter()).fold((i64::MAX, i64::MIN), |(l, h), &id| (l.min(id), h.max(id))));
    let (low, high) = bounds.into_iter().fold((i64::MAX, i64::MIN), |(l, h), (a, b)| (l.min(a), h.max(b)));
    if low > high {
        return Vec::new();
    }
    let span = (high - low) as u64 / RANGES as u64 + 1;
    let cut: Vec<Vec<Vec<i64>>> = laps::parallel::map(&shares, |_, share| {
        let mut ranges = vec![Vec::new(); RANGES];
        for &id in share.iter().flat_map(|list| list.iter()) {
            ranges[((id - low) as u64 / span) as usize].push(id);
        }
        ranges
    });
    let ranges: Vec<usize> = (0..RANGES).collect();
    laps::parallel::map(&ranges, |_, &range| {
        let mut ids: Vec<i64> = cut.iter().flat_map(|ranges| ranges[range].iter().copied()).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    })
    .concat()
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
/// `network::join` takes up where a landmark's deck ends), counts, and
/// the outlines of the land in the file's order, each whole (`land`).
/// Reads the file twice: it holds nodes before the ways that use them.
pub fn ways(path: &Path, jurisdiction: Jurisdiction, region: &Region) -> Result<(Vec<Way>, Vec<Way>, Counts, Vec<Outline>), String> {
    let taken: Vec<Taken> = mapfile::gather(path, |element, out| {
        let Element::Way(way) = element else { return };
        let tags: Vec<(&str, &str)> = way.tags().collect();
        let tag = |key: &str| tags.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
        if let Some(source) = crate::land::source(&tag) {
            let nodes: Vec<i64> = way.refs().collect();
            if nodes.len() >= 4 && nodes.first() == nodes.last() {
                out.push(Taken::Outline(source, nodes));
            }
        }
        let described = match rules::describe(&tag, jurisdiction) {
            Ok(None) => return,
            Ok(Some(described)) => Ok(described),
            Err(why) => Err(why),
        };
        let span = (described == Err(Omitted::Bridge))
            .then(|| rules::describe(&|key| if key == "bridge" { None } else { tag(key) }, jurisdiction).ok().flatten())
            .flatten();
        out.push(Taken::Road(Raw { id: way.id(), nodes: way.refs().collect(), described, span }));
    })?;
    laps::lap("reading the map: its ways");
    let (mut raw, mut outlines) = (Vec::new(), Vec::new());
    for t in taken {
        match t {
            Taken::Road(r) => raw.push(r),
            Taken::Outline(source, nodes) => outlines.push((source, nodes)),
        }
    }

    // The file's blocks are read on threads and come back in any order:
    // in the order of the ways' ids, so that sums over them (the
    // lengths the report gives) are the same from run to run.
    raw.sort_by_key(|way| way.id);
    let lists: Vec<&[i64]> = raw.iter().map(|way| way.nodes.as_slice()).chain(outlines.iter().map(|(_, nodes)| nodes.as_slice())).collect();
    let wanted = sorted(&lists);
    drop(lists);
    laps::lap("reading the map: the nodes wanted");
    let mut places: Vec<(i64, f64, f64)> = mapfile::gather(path, |element, out| out.extend((|element| {
                let (id, lat, lon) = match element {
                    Element::Node(n) => (n.id(), n.lat(), n.lon()),
                    Element::DenseNode(n) => (n.id(), n.lat(), n.lon()),
                    _ => return Vec::new(),
                };
                if wanted.binary_search(&id).is_ok() { vec![(id, lat, lon)] } else { Vec::new() }
            })(element)))?;
    laps::lap("reading the map: its nodes");
    places.sort_unstable_by_key(|place| place.0);
    drop(wanted);
    laps::lap("reading the map: the nodes sorted");
    let place = |id: i64| places.binary_search_by_key(&id, |p| p.0).ok().map(|n| (places[n].1, places[n].2));
    // An outline is taken only if the file has all of it.
    let outlines: Vec<Outline> = laps::parallel::map(&outlines, |_, (source, nodes)| Some(Outline { source: *source, points: nodes.iter().map(|&id| place(id)).collect::<Option<_>>()? }))
        .into_iter()
        .flatten()
        .collect();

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
            Way { id: way.id, described, nodes, points, chain: 0, lit: false }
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
    Ok((ways, spans, counts, outlines))
}

#[cfg(test)]
mod tests {
    #[test]
    fn ids_come_sorted_and_each_once() {
        let ids: Vec<i64> = (0..100_000i64).map(|n| (n * 7_919) % 50_021 * 1_000_003 - 3).chain([i64::from(i32::MAX), -3, -3]).collect();
        let mut expected = ids.clone();
        expected.sort_unstable();
        expected.dedup();
        let lists: Vec<&[i64]> = ids.chunks(77).collect();
        assert_eq!(super::sorted(&lists), expected);
        assert!(super::sorted(&[]).is_empty());
        assert_eq!(super::sorted(&[&[5, 5], &[]]), vec![5]);
    }
}
