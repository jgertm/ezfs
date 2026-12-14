//! Reads the roads and railways out of an OpenStreetMap file.

use std::collections::BTreeMap;
use std::path::Path;

use osmpbf::Element;
use road::Jurisdiction;
use road::class::Class;
use road::rules::{self, Described, Omitted};

use crate::network::Region;

/// A way that is drawn.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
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
    /// Explicit OSM lighting takes precedence over the built-up-land fallback.
    pub mapped_lit: Option<bool>,
    /// What its route reads of its tags (`routes`).
    pub tags: crate::routes::Tags,
    /// Its place on its route, if its class has traffic: `routes::assign`.
    pub route: Option<crate::routes::OnRoute>,
}

/// What the file had.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default)]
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
    mapped_lit: Option<bool>,
    id: i64,
    nodes: Vec<i64>,
    described: Result<Described, Omitted>,
    /// A bridge as it would be on the ground.
    span: Option<Described>,
    /// A tunnel of a class with traffic as it would be on the ground:
    /// for its route only (`routes`).
    tunnel: Option<Described>,
    tags: crate::routes::Tags,
}

/// A closed outline of the land the light is made from (`land`): what
/// it is, and its points, latitude and longitude, degrees.
#[derive(serde::Serialize, serde::Deserialize)]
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
/// the outlines of the land in the file's order, each whole (`land`),
/// and the tunnels of the classes with traffic as they would lie on the
/// ground, for their routes (`routes`). Each compressed block is decoded once. Keep nodes and tagged ways in separate
/// arrays until the references can be joined, including across PBF blocks.
pub fn ways(path: &Path, jurisdiction: Jurisdiction, region: &Region) -> Result<(Vec<Way>, Vec<Way>, Counts, Vec<Outline>, Vec<Way>), String> {
    let (taken, mut places) = mapfile::fold(
        path,
        || (Vec::new(), Vec::new()),
        |element, (out, nodes)| {
            let way = match element {
                Element::Node(n) => {
                    nodes.push((n.id(), n.lat(), n.lon()));
                    return;
                }
                Element::DenseNode(n) => {
                    nodes.push((n.id(), n.lat(), n.lon()));
                    return;
                }
                Element::Way(w) => w,
                _ => return,
            };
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
                .then(|| {
                    rules::describe(&|key| if key == "bridge" { None } else { tag(key) }, jurisdiction)
                        .ok()
                        .flatten()
                })
                .flatten();
            let mapped_lit = match tag("lit") {
                Some("yes" | "24/7" | "automatic") => Some(true),
                Some("no") => Some(false),
                _ => None,
            };
            let tunnel = (described == Err(Omitted::Tunnel))
                .then(|| {
                    let hidden = |key: &str| matches!(key, "tunnel" | "covered" | "indoor" | "location");
                    rules::describe(&|key| if hidden(key) { None } else { tag(key) }, jurisdiction).ok().flatten()
                })
                .flatten()
                .filter(|d| road::traffic::carries(d.class));
            let tags = if Class::of(&tag).is_some_and(road::traffic::carries) { crate::routes::tags(&tag) } else { Default::default() };
            out.push(Taken::Road(Raw {
                mapped_lit,
                id: way.id(),
                nodes: way.refs().collect(),
                described,
                span,
                tunnel,
                tags,
            }));
        },
        |(mut ways, mut nodes), (mut w, mut n)| {
            ways.append(&mut w);
            nodes.append(&mut n);
            (ways, nodes)
        },
    )?;
    laps::lap("reading the map: ways and nodes");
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
    places.sort_unstable_by_key(|place| place.0);
    laps::lap("reading the map: the nodes sorted");
    // Node IDs are sparse but cluster within each PBF block. Search the
    // occupied 64k-ID bucket instead of the whole regional coordinate array.
    let mut ranges = laps::ids::IdMap::default();
    for (i, p) in places.iter().enumerate() {
        ranges.entry(p.0 >> 16).or_insert(i..i + 1).end = i + 1;
    }
    let place = |id: i64| {
        let slice = &places[ranges.get(&(id >> 16))?.clone()];
        let i = slice.binary_search_by_key(&id, |p| p.0).ok()?;
        Some((slice[i].1, slice[i].2))
    };
    // lay() uses the mean vertex position to decide which region owns
    // an outline. Avoid writing Northern California's other outlines.
    let outlines: Vec<Outline> = laps::parallel::map(&outlines, |_, (source, nodes)| {
        let points: Vec<_> = nodes.iter().map(|&id| place(id)).collect::<Option<_>>()?;
        let middle = crate::land::middle(&points);
        region.in_blocks(middle).then_some(Outline { source: *source, points })
    })
    .into_iter()
    .flatten()
    .collect();

    let mut counts = Counts::default();
    let (mut ways, mut spans, mut tunnels) = (Vec::new(), Vec::new(), Vec::new());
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
            Way {
                id: way.id,
                described,
                nodes,
                points,
                chain: 0,
                lit: false,
                mapped_lit: way.mapped_lit,
                tags: way.tags.clone(),
                route: None,
            }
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
                if let Some(described) = way.tunnel.clone().filter(|d| region.holds(&points, d.min_level)) {
                    tunnels.push(make(described, nodes.clone(), points.clone()));
                }
                if let Some(described) = way.span {
                    spans.push(make(described, nodes, points));
                }
            }
        }
    }
    ways.sort_by_key(|way| way.id);
    spans.sort_by_key(|way| way.id);
    tunnels.sort_by_key(|way| way.id);
    Ok((ways, spans, counts, outlines, tunnels))
}
