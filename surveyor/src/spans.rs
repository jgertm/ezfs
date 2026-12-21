//! Every bridge deck of a region, as the map has it and as the terrain,
//! the inventory and lidar measure it: `landmark::span` has the file
//! and says what each number rests on.
//!
//! The steps:
//!
//! 1. Read every way that is drawn (`road::rules`), and every waterway,
//!    with a node in the region.
//! 2. Join bridge ways into decks: two that end on a node no other way
//!    touches run on into each other; where three or more meet in the
//!    air, the straightest pair runs on and the rest end on it.
//! 3. Take a footway or cycleway mapped beside a road on the same
//!    bridge, and a carriageway mapped so close beside another that
//!    their widths overlap, into that deck as a way of its own.
//! 4. For each deck: the terrain under its axis and at its ends, what
//!    passes under it, the deck's own heights where lidar classified
//!    returns as bridge deck, and its record in the inventory.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use geodesy::Geodetic;
use glam::DVec2;
use landmark_ground::Ground;
use landmark::nbi::Record;
use landmark::span::{Branch, Crossing, End, Matched, Span, Spans, Under, Way, FORMAT};
use osmpbf::Element;
use road::rules::{self, Described, Omitted};
use road::{Class, Jurisdiction};
use source::Bounds;

use crate::axis::Axis;
use crate::lidar;

/// How far a deck's ends are followed on along the road on the ground,
/// m: as far as a deck may have to be carried on to come down to it at
/// a grade of 6 % from the clearance over a freeway and the girders,
/// about 7 m.
const APPROACH: f64 = 400.0;

/// How near to a node a deck or its approaches share a way meets them
/// for the way to join there and not pass under, m: chosen, about the
/// map's precision.
const JOINED: f64 = 1.0;

/// How far a road that joins an approach is followed away from it, m:
/// chosen, as far as a ramp needs to come down at 8 % with its curves
/// from the height an approach is at where roads join it.
const BRANCH: f64 = 300.0;

/// How far from a deck's end a junction on its approach has its
/// branches followed, m: chosen, as far as an approach stands above its
/// ground by more than a few decimetres at the grades and curves of
/// `landmark::grade`.
const JOINS: f64 = 250.0;

/// How far from a deck's axis, approaches and all, the roads on the
/// ground beside it are listed, m: chosen, as far as the side of an
/// embankment ten metres high reaches at 1:2, and the road's width.
const BESIDE: f64 = 60.0;

/// The coarse cells the roads near decks are found by, degrees: about
/// 550 m, so that two either side of a deck's cell hold every road an
/// approach and a branch reach.
const NEAR_CELL: f64 = 0.005;

/// A road followed on the ground from a node (`follow`).
#[derive(Default)]
struct Followed {
    /// Its points after the node it starts at, latitude and longitude.
    points: Vec<(f64, f64)>,
    ways: Vec<i64>,
    /// The `surface` tag of its first way, empty where it has none.
    surface: Option<String>,
    nodes: HashSet<i64>,
    /// Where other roads leave it: the distance from its start, m, the
    /// node's point, and each other road as (way, its node's index, the
    /// way along it, -1 or 1).
    junctions: Vec<(f64, i64, (f64, f64), Vec<(usize, usize, isize)>)>,
}

/// Metres east and north from `from` to `to`, degrees.
fn offset(from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    let scale = road::dimensions::metres_per_degree(from.0);
    ((to.1 - from.1) * scale[0], (to.0 - from.0) * scale[1])
}

/// Follows the road on the ground from `node`, at `point`, as straight
/// on as it runs from `heading` (east and north): at each node, the way
/// that turns least from the way so far, if it turns by less than 45°;
/// as far as `limit` m, the terrain's edge, or a node of a bridge. The
/// other roads at each node it passes are its junctions. `first`, if
/// given, is the way and direction to set out on.
fn follow(ways: &[Mapped], node_ways: &HashMap<i64, Vec<(usize, usize)>>, ground: &Ground, node: i64, point: (f64, f64), heading: (f64, f64), first: Option<(usize, usize, isize)>, limit: f64) -> Followed {
    let mut out = Followed::default();
    let (mut node, mut here, mut heading) = (node, point, heading);
    let mut came: Option<(usize, usize)> = None;
    let mut back: Option<(f64, f64)> = None;
    let mut travelled = 0.0;
    let mut first = first;
    loop {
        let touching = node_ways.get(&node).map(|v| v.as_slice()).unwrap_or(&[]);
        // Another deck's node: the road goes onto a bridge here.
        if travelled > 0.0 && touching.iter().any(|&(w, _)| ways[w].is_bridge()) {
            break;
        }
        let options: Vec<(usize, usize, isize)> = touching
            .iter()
            .filter(|&&(w, _)| !ways[w].is_bridge())
            .flat_map(|&(w, k)| [-1isize, 1].into_iter().map(move |d| (w, k, d)))
            .filter(|&(w, k, d)| {
                let next = k as isize + d;
                next >= 0 && (next as usize) < ways[w].points.len() && came != Some((w, next as usize)) && ways[w].points[next as usize] != here && Some(ways[w].points[next as usize]) != back
            })
            .collect();
        let turn = |&(w, k, d): &(usize, usize, isize)| {
            let (x, y) = offset(here, ways[w].points[(k as isize + d) as usize]);
            let l = x.hypot(y).max(1e-9);
            (x / l) * heading.0 + (y / l) * heading.1
        };
        let pick = match first.take() {
            Some(f) => Some(f),
            None => options.iter().copied().filter(|o| turn(o) > 45f64.to_radians().cos()).max_by(|a, b| turn(a).total_cmp(&turn(b))),
        };
        let others: Vec<(usize, usize, isize)> = options.iter().copied().filter(|o| Some(*o) != pick).collect();
        if !others.is_empty() {
            out.junctions.push((travelled, node, here, others));
        }
        let Some((w, k, d)) = pick else { break };
        let way = &ways[w];
        if out.ways.last() != Some(&way.id) {
            if out.ways.is_empty() {
                out.surface = Some(match &way.kind {
                    Kind::Road { tags, .. } => tags.get("surface").cloned().unwrap_or_default(),
                    _ => String::new(),
                });
            }
            out.ways.push(way.id);
        }
        let next = (k as isize + d) as usize;
        let p = way.points[next];
        if !ground.covers(p.0, p.1) {
            break;
        }
        let (x, y) = offset(here, p);
        let step = x.hypot(y);
        if travelled + step >= limit {
            let t = (limit - travelled) / step.max(1e-9);
            out.points.push((here.0 + (p.0 - here.0) * t, here.1 + (p.1 - here.1) * t));
            break;
        }
        travelled += step;
        if step > 1e-6 {
            heading = (x / step, y / step);
        }
        came = Some((w, k));
        back = Some(here);
        here = p;
        node = way.nodes[next];
        out.points.push(p);
        out.nodes.insert(node);
    }
    out
}

/// The tags kept of a way on a bridge: what `road::rules::describe`
/// reads, and the names.
const KEPT: [&str; 18] = [
    "highway", "railway", "lanes", "width", "surface", "oneway", "junction", "service", "area", "footway", "path", "cycleway", "name", "ref", "layer", "bridge",
    "bridge:structure", "tunnel",
];

/// What a way is, as far as decks go.
#[derive(Clone, Debug)]
enum Kind {
    /// A way that is drawn, on a bridge or not.
    Road { described: Described, bridge: bool, layer: i8, tags: BTreeMap<String, String> },
    CableDeck,
    Support,
    /// A road or railway not drawn because it is under ground.
    Buried,
    /// A waterway that flows in the open: its kind and width, m.
    Water { what: String, width: f64 },
}

#[derive(Clone, Debug)]
struct Mapped {
    id: i64,
    kind: Kind,
    nodes: Vec<i64>,
    /// Latitude, longitude, degrees.
    points: Vec<(f64, f64)>,
    name: String,
}

impl Mapped {
    fn road(&self) -> Option<(&Described, bool, i8)> {
        match &self.kind {
            Kind::Road { described, bridge, layer, .. } => Some((described, *bridge, *layer)),
            _ => None,
        }
    }
    fn is_bridge(&self) -> bool {
        self.road().is_some_and(|r| r.1)
    }
}

/// The width of a waterway where it has no `width` tag, m: chosen.
/// OpenStreetMap's "Key:waterway": a stream is one "an active, able-
/// bodied person can jump over", a river wider.
fn water_width(what: &str) -> f64 {
    match what {
        "river" => 15.0,
        "canal" => 8.0,
        "stream" => 3.0,
        _ => 2.0,
    }
}

/// Reads every way of interest with a node in `region`, oriented as
/// its traffic runs.
fn read(path: &Path, jurisdiction: Jurisdiction, region: Bounds) -> Result<Vec<Mapped>, String> {
    struct Raw {
        id: i64,
        nodes: Vec<i64>,
        kind: Kind,
        name: String,
    }
    let map = mapfile::Map::open(path)?;
    let raw: Vec<Raw> = map.gather(mapfile::WAYS, |element, out| out.extend((|element| {
                let Element::Way(way) = element else { return Vec::new() };
                let tags: Vec<(&str, &str)> = way.tags().collect();
                let tag = |key: &str| tags.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
                let name = tag("name").or(tag("ref")).unwrap_or("").to_string();
                let kind = if tag("man_made") == Some("bridge") && tag("bridge:structure").is_some_and(cable) {
                    Kind::CableDeck
                } else if matches!(tag("bridge:support"), Some("pylon" | "pier")) && !tag("min_height").is_some_and(|v| v != "0") {
                    Kind::Support
                } else if let Some(what) = tag("waterway") {
                    if !matches!(what, "river" | "stream" | "canal" | "drain" | "ditch") || tag("tunnel").is_some_and(|t| t != "no") {
                        return Vec::new();
                    }
                    let width = tag("width").and_then(|w| w.trim_end_matches(" m").parse::<f64>().ok()).filter(|w| *w > 0.3 && *w < 500.0).unwrap_or(water_width(what));
                    Kind::Water { what: what.to_string(), width }
                } else {
                    let bridge = tag("bridge").is_some_and(|v| v != "no");
                    let off_bridge = |key: &str| if key == "bridge" { None } else { tag(key) };
                    match rules::describe(&off_bridge, jurisdiction) {
                        Ok(Some(described)) => {
                            let layer = tag("layer").and_then(|l| l.trim().parse::<i8>().ok()).unwrap_or(if bridge { 1 } else { 0 });
                            let kept = if bridge {
                                KEPT.iter().filter_map(|&k| Some((k.to_string(), tag(k)?.to_string()))).collect()
                            } else {
                                BTreeMap::new()
                            };
                            Kind::Road { described, bridge, layer, tags: kept }
                        }
                        Err(Omitted::Tunnel) => Kind::Buried,
                        _ => return Vec::new(),
                    }
                };
                vec![Raw { id: way.id(), nodes: way.refs().collect(), kind, name }]
            })(element)))?;
    laps::lap("  the map's ways");
    let mut wanted: Vec<i64> = raw.iter().flat_map(|w| w.nodes.iter().copied()).collect();
    laps::parallel::sort_by(&mut wanted, i64::cmp);
    wanted.dedup();
    laps::lap("  their nodes' numbers sorted");
    let mut places: Vec<(i64, f64, f64)> = map.gather(mapfile::NODES, |element, out| out.extend((|element| {
                let (id, lat, lon) = match element {
                    Element::Node(n) => (n.id(), n.lat(), n.lon()),
                    Element::DenseNode(n) => (n.id(), n.lat(), n.lon()),
                    _ => return Vec::new(),
                };
                if wanted.binary_search(&id).is_ok() { vec![(id, lat, lon)] } else { Vec::new() }
            })(element)))?;
    laps::lap("  the map's nodes");
    // A sorted map gives them in order.
    if !places.is_sorted_by_key(|p| p.0) {
        places.sort_unstable_by_key(|p| p.0);
    }
    drop(wanted);
    let place = |id: i64| places.binary_search_by_key(&id, |p| p.0).ok().map(|n| (places[n].1, places[n].2));
    let inside = |&(lat, lon): &(f64, f64)| lat >= region.south && lat <= region.north && lon >= region.west && lon <= region.east;
    // Each way's nodes are looked up among tens of millions: on every core.
    let mut out: Vec<Mapped> = laps::parallel::map(&raw, |_, way| {
        let (mut nodes, mut points): (Vec<i64>, Vec<(f64, f64)>) = way.nodes.iter().filter_map(|&id| Some((id, place(id)?))).unzip();
        if points.len() < 2 || !points.iter().any(inside) {
            return None;
        }
        if let Kind::Road { described, .. } = &way.kind
            && described.reversed
        {
            nodes.reverse();
            points.reverse();
        }
        Some(Mapped { id: way.id, kind: way.kind.clone(), nodes, points, name: way.name.clone() })
    })
    .into_iter()
    .flatten()
    .collect();
    out.sort_by_key(|w| w.id);
    Ok(out)
}

/// A deck being put together: its ways in order, each forwards or not.
#[derive(Clone, Debug)]
struct Chain {
    ways: Vec<(usize, bool)>,
}

/// The bearing of a way's last piece at one end, pointing out of it:
/// east and north, unit.
fn heading(points: &[(f64, f64)], at_end: bool) -> (f64, f64) {
    let (a, b) = if at_end { (points[points.len() - 2], points[points.len() - 1]) } else { (points[1], points[0]) };
    let scale = road::dimensions::metres_per_degree(a.0);
    let (x, y) = ((b.1 - a.1) * scale[0], (b.0 - a.0) * scale[1]);
    let l = x.hypot(y).max(1e-9);
    (x / l, y / l)
}

/// How much a change of `layer` counts against a pair of bridge ways
/// that run on into each other where three or more meet, as an angle,
/// radians: chosen, more than any pair that runs on is apart (35°). The
/// map's layer orders crossings; it does not divide a structure.
const STRUCTURE: f64 = 1.0;

/// The `layer` of a way of a deck: its tag, or 1, as the map has a
/// bridge without one.
pub fn way_layer(way: &Way) -> i8 {
    way.tags.get("layer").and_then(|l| l.trim().parse::<i8>().ok()).unwrap_or(1)
}

/// Joins the bridge ways into decks. Returns the chains and, for each
/// end of each chain, the chain it ends on in the air, if it does.
fn chains(ways: &[Mapped]) -> Vec<Chain> {
    let bridges: Vec<usize> = (0..ways.len()).filter(|&n| ways[n].is_bridge()).collect();
    let bridge_nodes: HashSet<i64> = bridges.iter().flat_map(|&n| ways[n].nodes.iter().copied()).collect();
    // Who touches each node of a bridge: the way, and which end (0, 1)
    // or the middle (2).
    let mut touching: HashMap<i64, Vec<(usize, u8)>> = HashMap::new();
    for (index, way) in ways.iter().enumerate() {
        if way.road().is_none() {
            continue;
        }
        let last = way.nodes.len() - 1;
        for (n, node) in way.nodes.iter().enumerate() {
            if bridge_nodes.contains(node) {
                let at = if n == 0 { 0 } else if n == last { 1 } else { 2 };
                touching.entry(*node).or_default().push((index, at));
            }
        }
    }
    // The way each bridge way's end runs on into: (way, its end).
    let mut partner: HashMap<(usize, u8), (usize, u8)> = HashMap::new();
    let mut nodes: Vec<&i64> = touching.keys().collect();
    nodes.sort();
    for node in nodes {
        let here = &touching[node];
        if here.iter().any(|&(w, _)| !ways[w].is_bridge()) {
            continue;
        }
        let ends: Vec<(usize, u8)> = here.iter().copied().filter(|&(_, at)| at < 2).collect();
        if ends.len() < 2 {
            continue;
        }
        let layer = |w: usize| ways[w].road().map(|r| r.2);
        // Where two bridge ways alone meet end to end, the road runs on
        // in the air: one structure, whatever the layers and the angle
        // (`STRUCTURE`). Where more meet, the straightest pair whose
        // traffic can run through runs on, a pair of one layer before
        // one that changes layer: for two one-way ways, one ending and
        // one beginning.
        let alone = here.len() == 2 && ends.len() == 2;
        let mut best: Option<(f64, (usize, u8), (usize, u8))> = None;
        for i in 0..ends.len() {
            for j in i + 1..ends.len() {
                let ((a, ea), (b, eb)) = (ends[i], ends[j]);
                if a == b {
                    continue;
                }
                let one_way = |w: usize| ways[w].road().is_some_and(|r| r.0.one_way);
                if ea == eb && one_way(a) && one_way(b) {
                    continue;
                }
                let ha = heading(&ways[a].points, ea == 1);
                let hb = heading(&ways[b].points, eb == 1);
                // Pointing out of each end: straight through is opposite.
                let deflection = (-(ha.0 * hb.0 + ha.1 * hb.1)).clamp(-1.0, 1.0).acos();
                let score = deflection + if layer(a) == layer(b) { 0.0 } else { STRUCTURE };
                if (alone || deflection < 35f64.to_radians()) && best.is_none_or(|b| score < b.0) {
                    best = Some((score, (a, ea), (b, eb)));
                }
            }
        }
        if let Some((_, a, b)) = best {
            partner.insert(a, b);
            partner.insert(b, a);
        }
    }
    let mut taken = vec![false; ways.len()];
    let mut out = Vec::new();
    // From a way whose beginning runs on into nothing; then rings.
    let starts: Vec<usize> = bridges.iter().copied().filter(|&w| !partner.contains_key(&(w, 0))).chain(bridges.iter().copied()).collect();
    for start in starts {
        if taken[start] {
            continue;
        }
        let mut chain = Chain { ways: Vec::new() };
        let (mut way, mut forwards) = (start, true);
        loop {
            taken[way] = true;
            chain.ways.push((way, forwards));
            let leaving = if forwards { 1 } else { 0 };
            match partner.get(&(way, leaving)) {
                Some(&(next, at)) if !taken[next] => {
                    way = next;
                    forwards = at == 0;
                }
                _ => break,
            }
        }
        // A deck runs as its one-way traffic does.
        let backwards = chain.ways.iter().filter(|&&(w, f)| !f && ways[w].road().is_some_and(|r| r.0.one_way)).count();
        let onwards = chain.ways.iter().filter(|&&(w, f)| f && ways[w].road().is_some_and(|r| r.0.one_way)).count();
        if backwards > onwards {
            chain.ways.reverse();
            chain.ways.iter_mut().for_each(|w| w.1 = !w.1);
        }
        out.push(chain);
    }
    out
}

/// A deck as it is being measured.
struct Deck {
    chain: Chain,
    axis: Axis,
    /// Node ids and points of the axis, in order.
    nodes: Vec<i64>,
    points: Vec<(f64, f64)>,
    layer: i8,
    described: Described,
    ways: Vec<Way>,
    /// Ways taken into it from other chains, whose nodes it also has.
    absorbed: Vec<i64>,
    alive: bool,
}

fn axis_of(points: &[(f64, f64)]) -> Axis {
    let g: Vec<Geodetic> = points.iter().map(|&(lat, lon)| Geodetic::from_degrees(lat, lon, 0.0)).collect();
    Axis::new(&g, 0.0)
}

fn decks(ways: &[Mapped], chains: Vec<Chain>) -> Vec<Deck> {
    let mut out = Vec::new();
    for chain in chains {
        let (mut nodes, mut points) = (Vec::new(), Vec::new());
        let mut pieces = Vec::new();
        for &(w, forwards) in &chain.ways {
            let way = &ways[w];
            let (mut n, mut p) = (way.nodes.clone(), way.points.clone());
            if !forwards {
                n.reverse();
                p.reverse();
            }
            let from = if nodes.is_empty() { 0 } else { 1 };
            let start = points.len().saturating_sub(1);
            nodes.extend_from_slice(&n[from..]);
            points.extend_from_slice(&p[from..]);
            pieces.push((w, forwards, start, points.len() - 1));
        }
        // Points repeated where a way doubles back on itself are left
        // out: an axis has no pieces of no length.
        let mut keep = vec![true; points.len()];
        for n in 1..points.len() {
            if points[n] == points[n - 1] {
                keep[n] = false;
            }
        }
        if keep.iter().filter(|k| **k).count() < 2 {
            continue;
        }
        let axis = axis_of(&points);
        let station_of: Vec<f64> = {
            let mut s = vec![0.0];
            for pair in points.windows(2) {
                let (a, b) = (Geodetic::from_degrees(pair[0].0, pair[0].1, 0.0), Geodetic::from_degrees(pair[1].0, pair[1].1, 0.0));
                s.push(s[s.len() - 1] + geodesy::to_ecef(a).distance(geodesy::to_ecef(b)));
            }
            s
        };
        let Some((described, _, layer)) = ways[chain.ways[0].0].road().map(|(d, b, l)| (*d, b, l)) else { continue };
        let deck_ways = pieces
            .iter()
            .map(|&(w, forwards, a, b)| {
                let Kind::Road { tags, .. } = &ways[w].kind else { unreachable!() };
                let mut tags = tags.clone();
                tags.remove("bridge");
                Way { id: ways[w].id, tags, offset: 0.0, direction: if forwards { 1 } else { -1 }, stations: [station_of[a], station_of[b]], ground: [0.0; 2] }
            })
            .collect();
        out.push(Deck { chain, axis, nodes, points, layer, described, ways: deck_ways, absorbed: Vec::new(), alive: true });
    }
    out
}

/// The shortest bridge of a road or a railway that is made a deck, m:
/// chosen. A culvert or a street over a creek is a few metres of road
/// at the ground's height, which from the air is the road; under 30 m
/// were 8,269 of the bay area's 15,558 decks and 15 % of their length.
const MIN_ROAD: f64 = 30.0;

/// The shortest bridge of a path, a cycleway or a track that is made a
/// deck, m: chosen. A footbridge is 2 to 4 m wide; one over a freeway
/// is 100 m and more and stands out, one over a ditch does not.
const MIN_PATH: f64 = 100.0;

/// The shortest bridge of a class that is made a deck. A shorter one's
/// way is drawn on the ground, like any bridge of no deck (`paver`).
fn shortest(class: Class) -> f64 {
    match class {
        Class::Track | Class::Cycleway | Class::Footway | Class::Path => MIN_PATH,
        _ => MIN_ROAD,
    }
}

fn length(deck: &Deck) -> f64 {
    deck.axis.last()
}

/// Takes footways and cycleways mapped beside a road on the same
/// bridge, and carriageways mapped so close beside another that their
/// widths overlap, into that road's deck.
fn absorb(ways: &[Mapped], decks: &mut [Deck]) {
    // Decks by the cells of a coarse grid they pass through.
    const CELL: f64 = 0.002;
    let cell = |(lat, lon): (f64, f64)| ((lat / CELL).floor() as i32, (lon / CELL).floor() as i32);
    let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (n, deck) in decks.iter().enumerate() {
        let mut cells: Vec<(i32, i32)> = deck.points.iter().map(|&p| cell(p)).collect();
        cells.sort();
        cells.dedup();
        for c in cells {
            grid.entry(c).or_default().push(n);
        }
    }
    let is_path = |d: &Described| matches!(d.class, Class::Footway | Class::Cycleway | Class::Path);
    // Paths first, then the narrower of two carriageways into the wider.
    let mut order: Vec<usize> = (0..decks.len()).collect();
    order.sort_by(|&a, &b| (!is_path(&decks[a].described), decks[a].described.width).partial_cmp(&(!is_path(&decks[b].described), decks[b].described.width)).unwrap());
    for a in order {
        if !decks[a].alive || decks[a].ways.len() != decks[a].chain.ways.len() {
            continue;
        }
        let (da, la) = (decks[a].described, length(&decks[a]));
        // Samples of this deck every 5 m.
        let count = (la / 5.0).ceil().max(1.0) as usize;
        let samples: Vec<Geodetic> = (0..=count).map(|k| decks[a].axis.position(la * k as f64 / count as f64, 0.0)).collect();
        let mut near: Vec<usize> = samples.iter().flat_map(|g| grid.get(&cell((g.lat.to_degrees(), g.lon.to_degrees()))).cloned().unwrap_or_default()).collect();
        near.sort();
        near.dedup();
        let mut best: Option<(f64, usize, Vec<(f64, f64)>)> = None;
        for b in near {
            let db = decks[b].described;
            if b == a || !decks[b].alive || decks[b].layer != decks[a].layer || is_path(&db) {
                continue;
            }
            // A track goes only into another track's deck, and a road
            // only into a road's.
            if da.class.is_railway() != db.class.is_railway() {
                continue;
            }
            // A carriageway goes into a wider one; a path into a road.
            if !is_path(&da) && (db.width < da.width || (db.width == da.width && b > a)) {
                continue;
            }
            let lb = length(&decks[b]);
            let located: Vec<(f64, f64)> = samples.iter().map(|g| decks[b].axis.locate(g.lat, g.lon)).collect();
            // Tracks side by side on one bridge are as far apart as their
            // centres, about 4.5 m, more than their ballast is wide: one
            // deck carries them, as one does a footway beside a road.
            let reach = db.width / 2.0 + da.width / 2.0 + if is_path(&da) || da.class.is_railway() { 2.0 } else { 0.0 };
            let beside = located.iter().filter(|(s, o)| *s >= -5.0 && *s <= lb + 5.0 && o.abs() <= reach).count();
            if (beside as f64) < 0.8 * located.len() as f64 {
                continue;
            }
            // Side by side, not across: the offset holds steady.
            let offsets: Vec<f64> = located.iter().map(|l| l.1).collect();
            let mean = offsets.iter().sum::<f64>() / offsets.len() as f64;
            let spread = (offsets.iter().map(|o| (o - mean).powi(2)).sum::<f64>() / offsets.len() as f64).sqrt();
            if spread > 2.0 + 0.1 * reach {
                continue;
            }
            // A carriageway that is not as long as the deck it would go
            // into, by much, is a deck of its own.
            if !is_path(&da) && (la < 0.7 * lb || lb < 0.7 * la) {
                continue;
            }
            if best.as_ref().is_none_or(|x| spread < x.0) {
                best = Some((spread, b, located));
            }
        }
        let Some((_, b, located)) = best else { continue };
        let offset = located.iter().map(|l| l.1).sum::<f64>() / located.len() as f64;
        let (first, last) = (located[0].0, located[located.len() - 1].0);
        let lb = length(&decks[b]);
        let direction: i8 = if last >= first { 1 } else { -1 };
        let taken: Vec<Way> = decks[a]
            .ways
            .iter()
            .map(|w| {
                let at = |s: f64| {
                    let g = decks[a].axis.position(s, 0.0);
                    decks[b].axis.locate(g.lat, g.lon).0.clamp(0.0, lb)
                };
                let (s0, s1) = (at(w.stations[0]), at(w.stations[1]));
                Way {
                    id: w.id,
                    tags: w.tags.clone(),
                    offset,
                    direction: w.direction * direction,
                    stations: [s0.min(s1), s0.max(s1)],
                    ground: [0.0; 2],
                }
            })
            .collect();
        let ids: Vec<i64> = decks[a].chain.ways.iter().map(|&(w, _)| ways[w].id).collect();
        decks[b].ways.extend(taken);
        decks[b].absorbed.extend(ids);
        decks[a].alive = false;
    }
}

/// Segments of the ways that are drawn on the ground, and of the decks,
/// by the cells of a grid around the decks, for finding what crosses
/// under what.
struct Segments {
    cells: HashMap<(i32, i32), Vec<(u32, u32)>>,
}

const SEGMENT_CELL: f64 = 0.0005;

fn seg_cell(lat: f64, lon: f64) -> (i32, i32) {
    ((lat / SEGMENT_CELL).floor() as i32, (lon / SEGMENT_CELL).floor() as i32)
}

impl Segments {
    /// The segments of `lines` near `wanted` cells.
    fn new(lines: &[&[(f64, f64)]], wanted: &HashSet<(i32, i32)>) -> Segments {
        let mut cells: HashMap<(i32, i32), Vec<(u32, u32)>> = HashMap::new();
        for (l, line) in lines.iter().enumerate() {
            for (s, pair) in line.windows(2).enumerate() {
                let (a, b) = (seg_cell(pair[0].0, pair[0].1), seg_cell(pair[1].0, pair[1].1));
                for i in a.0.min(b.0)..=a.0.max(b.0) {
                    for j in a.1.min(b.1)..=a.1.max(b.1) {
                        if wanted.contains(&(i, j)) {
                            cells.entry((i, j)).or_default().push((l as u32, s as u32));
                        }
                    }
                }
            }
        }
        for list in cells.values_mut() {
            list.sort_unstable();
            list.dedup();
        }
        Segments { cells }
    }

    fn near(&self, line: &[(f64, f64)]) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for pair in line.windows(2) {
            let (a, b) = (seg_cell(pair[0].0, pair[0].1), seg_cell(pair[1].0, pair[1].1));
            for i in a.0.min(b.0)..=a.0.max(b.0) {
                for j in a.1.min(b.1)..=a.1.max(b.1) {
                    if let Some(list) = self.cells.get(&(i, j)) {
                        out.extend_from_slice(list);
                    }
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// Where two segments cross in a plane: the share of the way along
/// each.
fn intersect(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> Option<(f64, f64)> {
    let r = [b[0] - a[0], b[1] - a[1]];
    let s = [d[0] - c[0], d[1] - c[1]];
    let denom = r[0] * s[1] - r[1] * s[0];
    if denom.abs() < 1e-12 {
        return None;
    }
    let q = [c[0] - a[0], c[1] - a[1]];
    let t = (q[0] * s[1] - q[1] * s[0]) / denom;
    let u = (q[0] * r[1] - q[1] * r[0]) / denom;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u))
}

fn cable(kind: &str) -> bool {
    matches!(kind, "suspension" | "simple-suspension" | "self-anchored_suspension" | "cable-stayed")
}

/// Intersect each segment with the deck outline. A long segment can
/// cross the whole outline with both its end nodes outside it.
fn cable_intervals(span: &Span, outlines: &[&Mapped]) -> Vec<[f64; 2]> {
    let mut intervals = Vec::new();
    let mut station = 0.;
    for pair in span.axis.windows(2) {
        let [a,b] = [pair[0],pair[1]];
        let ecef = |[lat,lon]: [f64;2]| geodesy::to_ecef(Geodetic::from_degrees(lat,lon,0.));
        let length = ecef(a).distance(ecef(b));
        for outline in outlines {
            let edges = outline.points.windows(2);
            let mut cuts = vec![0.,1.];
            for edge in edges.clone() {
                if let Some((t,_)) = intersect(a,b,edge[0].into(),edge[1].into()) { cuts.push(t); }
            }
            cuts.sort_by(f64::total_cmp);
            for range in cuts.windows(2) {
                let t = (range[0]+range[1])/2.;
                let (lat,lon) = (a[0]+t*(b[0]-a[0]),a[1]+t*(b[1]-a[1]));
                let inside = edges.clone().filter(|e| (e[0].0>lat)!=(e[1].0>lat) && lon < e[0].1+(lat-e[0].0)*(e[1].1-e[0].1)/(e[1].0-e[0].0)).count()%2 == 1;
                if inside { intervals.push([station+range[0]*length,station+range[1]*length]); }
            }
        }
        station += length;
    }
    intervals.sort_by(|a,b| a[0].total_cmp(&b[0]));
    let mut merged: Vec<[f64;2]> = vec![];
    for pair in intervals {
        if let Some(last) = merged.last_mut() && pair[0] <= last[1]+0.01 { last[1]=last[1].max(pair[1]); }
        else { merged.push(pair); }
    }
    merged
}

/// What the inventory's name for a route and the map's have in common:
/// the numbers of routes, or the words of a street's name.
fn agree(facility: &str, names: &[&str]) -> bool {
    let words = |s: &str| -> Vec<String> {
        s.to_uppercase()
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(|w| match w {
                "ROAD" => "RD".to_string(),
                "STREET" => "ST".to_string(),
                "AVENUE" => "AVE".to_string(),
                "BOULEVARD" => "BLVD".to_string(),
                "DRIVE" => "DR".to_string(),
                "EXPRESSWAY" => "EXPWY".to_string(),
                "HIGHWAY" | "HWY" | "ROUTE" | "RTE" | "SR" | "US" | "I" | "CA" | "STATE" | "INTERSTATE" | "NB" | "SB" | "EB" | "WB" | "THE" | "OF" => String::new(),
                other => other.to_string(),
            })
            .filter(|w| !w.is_empty())
            .collect()
    };
    let theirs = words(facility);
    names.iter().any(|name| {
        let ours = words(name);
        let numbers = |ws: &[String]| ws.iter().filter(|w| w.chars().all(|c| c.is_ascii_digit())).cloned().collect::<HashSet<_>>();
        let (a, b) = (numbers(&theirs), numbers(&ours));
        if !a.is_empty() && !b.is_empty() {
            return !a.is_disjoint(&b);
        }
        let long = |ws: &[String]| ws.iter().filter(|w| w.len() >= 4).cloned().collect::<HashSet<_>>();
        !long(&theirs).is_disjoint(&long(&ours))
    })
}

pub struct Given<'a> {
    pub osm: &'a Path,
    pub snapshot: String,
    pub attribution: String,
    pub jurisdiction: Jurisdiction,
    pub region: Bounds,
    pub ground: &'a Ground,
    pub inventory: &'a Path,
    pub year: u32,
    pub lidar: &'a [PathBuf],
    pub survey: Option<String>,
    pub geoid18: &'a Path,
    pub step: f64,
    /// Ways that landmarks carry: a deck with any of them is theirs.
    pub profiles: &'a [PathBuf],
    pub cable_spans: Option<&'a Path>,
    pub taken: &'a [i64],
}

pub fn measure(given: Given) -> Result<(Spans, Vec<String>), String> {
    let mut notes = Vec::new();
    laps::lap("start");
    let ways = read(given.osm, given.jurisdiction, given.region)?;
    laps::lap("reading the map");
    let chains = chains(&ways);
    let mut decks = decks(&ways, chains);
    notes.push(format!("{} bridge ways, {} decks", ways.iter().filter(|w| w.is_bridge()).count(), decks.len()));
    // A deck must lie on the terrain's ground everywhere.
    decks.retain(|d| d.points.iter().all(|&(lat, lon)| given.ground.covers(lat, lon)));
    absorb(&ways, &mut decks);
    let before = decks.len();
    decks.retain(|d| d.alive);
    let landmarks = decks.len();
    decks.retain(|d| !d.chain.ways.iter().map(|&(w, _)| ways[w].id).chain(d.absorbed.iter().copied()).any(|id| given.taken.contains(&id)));
    notes.push(format!("{} decks left to the landmarks", landmarks - decks.len()));
    // Small bridges stay on the ground: see `MIN_ROAD` and `MIN_PATH`.
    let large = decks.len();
    decks.retain(|d| length(d) >= shortest(d.described.class));
    notes.push(format!("{} decks too short to be made, drawn on the ground", large - decks.len()));
    notes.push(format!("{} decks taken into others beside them, {} left", before - decks.len(), decks.len()));
    let step = given.step;
    let height = |lat: f64, lon: f64| given.ground.height(lat, lon).ok_or(format!("no terrain at {lat}, {lon}"));

    // What lies under decks: every way on the ground near one, and the
    // decks themselves.
    let mut wanted: HashSet<(i32, i32)> = HashSet::new();
    for deck in &decks {
        for pair in deck.points.windows(2) {
            let (a, b) = (seg_cell(pair[0].0, pair[0].1), seg_cell(pair[1].0, pair[1].1));
            for i in a.0.min(b.0) - 1..=a.0.max(b.0) + 1 {
                for j in a.1.min(b.1) - 1..=a.1.max(b.1) + 1 {
                    wanted.insert((i, j));
                }
            }
        }
    }
    let ground_ways: Vec<usize> = (0..ways.len()).filter(|&n| !ways[n].is_bridge() && matches!(ways[n].kind, Kind::Road { .. } | Kind::Water { .. })).collect();
    let ground_lines: Vec<&[(f64, f64)]> = ground_ways.iter().map(|&n| ways[n].points.as_slice()).collect();
    let on_ground = Segments::new(&ground_lines, &wanted);
    let deck_lines: Vec<&[(f64, f64)]> = decks.iter().map(|d| d.points.as_slice()).collect();
    let on_decks = Segments::new(&deck_lines, &wanted);
    // The nodes of each deck, to tell a way that joins it from one that
    // passes under.
    let deck_nodes: Vec<HashSet<i64>> = decks
        .iter()
        .map(|d| {
            let mut set: HashSet<i64> = d.nodes.iter().copied().collect();
            for id in &d.absorbed {
                if let Ok(n) = ways.binary_search_by_key(id, |w| w.id) {
                    set.extend(ways[n].nodes.iter().copied());
                }
            }
            set
        })
        .collect();
    let id_of: Vec<i64> = decks.iter().map(|d| ways[d.chain.ways[0].0].id).collect();
    // The nodes of decks that a way on the ground touches.
    let all_deck_nodes: HashSet<i64> = deck_nodes.iter().flatten().copied().collect();
    let ground_touch: HashSet<i64> = ways
        .iter()
        .filter(|w| !w.is_bridge() && w.road().is_some())
        .flat_map(|w| w.nodes.iter().copied().filter(|n| all_deck_nodes.contains(n)))
        .collect();

    laps::lap("the decks and what lies under them");
    // Lidar: the returns classified as bridge deck.
    let (deck_returns, covered) = if given.lidar.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        // Only where a deck's returns are looked for: `survey_cells`.
        let cells: HashSet<(i32, i32)> = decks.iter().flat_map(|deck| survey_cells(deck, length(deck))).collect();
        let near = |b: Bounds| {
            let (low, high) = (seg_cell(b.south, b.west), seg_cell(b.north, b.east));
            (low.0..=high.0).any(|i| (low.1..=high.1).any(|j| cells.contains(&(i, j))))
        };
        let (survey, covered) = lidar::of_class(given.lidar, lidar::class::BRIDGE_DECK, given.geoid18, given.region, &near)?;
        notes.push(format!("{} returns classified as bridge deck near decks in {} files", survey.returns.len(), covered.len()));

        (survey.returns, covered)
    };
    let mut returns_grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
    for (n, r) in deck_returns.iter().enumerate() {
        returns_grid.entry(seg_cell(r.lat.to_degrees(), r.lon.to_degrees())).or_default().push(n as u32);
    }

    laps::lap("the lidar's bridge decks");
    // The inventory, by the cells of a coarse grid.
    let (records, refused) = crate::nbi::records(given.inventory, given.year)?;
    notes.push(format!("{} records of the inventory, {refused} that do not decode", records.len()));
    let records: Vec<(Record, Option<f64>, String)> = records
        .into_iter()
        .filter(|(r, _, _)| r.lat >= given.region.south - 0.01 && r.lat <= given.region.north + 0.01 && r.lon >= given.region.west - 0.01 && r.lon <= given.region.east + 0.01)
        .collect();

    // The roads on the ground near decks: which ways touch each of
    // their nodes, to follow a road on from a deck's end.
    // Coarse cells of `NEAR_CELL` degrees, as far about each deck as an
    // approach and a branch off it reach.
    let near_cell = |lat: f64, lon: f64| ((lat / NEAR_CELL).floor() as i32, (lon / NEAR_CELL).floor() as i32);
    let mut near_cells: HashSet<(i32, i32)> = HashSet::new();
    for deck in &decks {
        for &(lat, lon) in &deck.points {
            let (i, j) = near_cell(lat, lon);
            for di in -2..=2 {
                for dj in -2..=2 {
                    near_cells.insert((i + di, j + dj));
                }
            }
        }
    }
    let mut node_ways: HashMap<i64, Vec<(usize, usize)>> = HashMap::new();
    for (w, way) in ways.iter().enumerate() {
        if way.road().is_none() {
            continue;
        }
        for (k, (node, p)) in way.nodes.iter().zip(&way.points).enumerate() {
            if near_cells.contains(&near_cell(p.0, p.1)) {
                node_ways.entry(*node).or_default().push((w, k));
            }
        }
    }

    // The segments of the roads on the ground in those cells, by cell.
    let mut beside_cells: HashMap<(i32, i32), Vec<(u32, u32)>> = HashMap::new();
    for (w, way) in ways.iter().enumerate() {
        if way.road().is_none_or(|r| r.1) {
            continue;
        }
        for (s, pair) in way.points.windows(2).enumerate() {
            let (a, b) = (near_cell(pair[0].0, pair[0].1), near_cell(pair[1].0, pair[1].1));
            for i in a.0.min(b.0)..=a.0.max(b.0) {
                for j in a.1.min(b.1)..=a.1.max(b.1) {
                    if near_cells.contains(&(i, j)) {
                        beside_cells.entry((i, j)).or_default().push((w as u32, s as u32));
                    }
                }
            }
        }
    }

    laps::lap("the inventory and the roads near decks");
    // Each deck by itself, on every core.
    let measured: Vec<Result<Span, String>> = laps::parallel::map(&decks, |n, deck| {
        let mapped_length = length(deck);
        // The road on the ground the deck's ends run on into, followed
        // as far as `APPROACH`, straight on through junctions: the road
        // comes down to the ground over it (`landmark::grade`). The
        // roads that join it there are its branches.
        let end_node = |end: usize| if end == 0 { deck.nodes[0] } else { deck.nodes[deck.nodes.len() - 1] };
        let approach = |end: usize| -> Followed {
            let node = end_node(end);
            if (0..decks.len()).any(|m| m != n && deck_nodes[m].contains(&node)) {
                return Followed::default();
            }
            let p = if end == 0 { deck.points[0] } else { deck.points[deck.points.len() - 1] };
            follow(&ways, &node_ways, &given.ground, node, p, heading(&deck.points, end == 1), None, APPROACH)
        };
        let followed = [approach(0), approach(1)];
        let (before, before_ways, before_nodes) = (&followed[0].points, &followed[0].ways, &followed[0].nodes);
        let (after, after_ways, after_nodes) = (&followed[1].points, &followed[1].ways, &followed[1].nodes);
        let full: Vec<(f64, f64)> = before.iter().rev().copied().chain(deck.points.iter().copied()).chain(after.iter().copied()).collect();
        let axis = axis_of(&full);
        let lead = {
            let mut l = 0.0;
            let mut last = deck.points[0];
            for &p in before {
                let (a, b) = (Geodetic::from_degrees(last.0, last.1, 0.0), Geodetic::from_degrees(p.0, p.1, 0.0));
                l += geodesy::to_ecef(a).distance(geodesy::to_ecef(b));
                last = p;
            }
            l
        };
        let length = axis.last();
        let mapped = [lead, lead + mapped_length];
        let connected: HashSet<i64> = deck_nodes[n].iter().chain(before_nodes).chain(after_nodes).copied().collect();
        let approach_ids: HashSet<i64> = before_ways.iter().chain(after_ways).copied().collect();
        let at = |s: f64| {
            let g = axis.position(s, 0.0);
            (g.lat.to_degrees(), g.lon.to_degrees())
        };
        let mut ground = Vec::new();
        let mut s = 0.0;
        while s < length - 1e-6 {
            let (lat, lon) = at(s);
            ground.push(height(lat, lon)?);
            s += step;
        }
        let (lat, lon) = at(length);
        ground.push(height(lat, lon)?);
        // The roads that join the approaches, each followed away from it.
        let mut branches = Vec::new();
        for (end, f) in followed.iter().enumerate() {
            for (distance, node, point, others) in f.junctions.iter().filter(|j| j.0 <= JOINS) {
                for &(w, k, d) in others {
                    let Kind::Road { described, .. } = &ways[w].kind else { continue };
                    let branch = follow(&ways, &node_ways, &given.ground, *node, *point, (0.0, 0.0), Some((w, k, d)), BRANCH);
                    if branch.points.is_empty() {
                        continue;
                    }
                    let line: Vec<(f64, f64)> = std::iter::once(*point).chain(branch.points.iter().copied()).collect();
                    branches.push(Branch {
                        station: if end == 0 { mapped[0] - distance } else { mapped[1] + distance },
                        way: ways[w].id,
                        class: described.class.name().to_string(),
                        width: described.width,
                        axis: line.iter().map(|&(lat, lon)| [lat, lon]).collect(),
                    });
                }
            }
        }
        // The other roads on the ground beside the axis.
        let beside = {
            let own: HashSet<i64> = approach_ids.iter().copied().chain(deck.chain.ways.iter().map(|&(w, _)| ways[w].id)).chain(deck.absorbed.iter().copied()).collect();
            let (lat0, lon0) = full[full.len() / 2];
            let scale = road::dimensions::metres_per_degree(lat0);
            let plane = |(lat, lon): (f64, f64)| DVec2::new((lon - lon0) * scale[0], (lat - lat0) * scale[1]);
            let line: Vec<DVec2> = full.iter().map(|&p| plane(p)).collect();
            let (low, high) = line.iter().fold((DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)), |(l, h), p| (l.min(*p), h.max(*p)));
            let (low, high) = (low - DVec2::splat(BESIDE), high + DVec2::splat(BESIDE));
            let near_axis = |q: DVec2| {
                q.cmpge(low).all()
                    && q.cmple(high).all()
                    && line.windows(2).any(|w| {
                        let ab = w[1] - w[0];
                        let t = ((q - w[0]).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
                        (w[0] + ab * t).distance(q) <= BESIDE
                    })
            };
            let mut cells: HashSet<(i32, i32)> = HashSet::new();
            for &(lat, lon) in &full {
                let (i, j) = near_cell(lat, lon);
                for di in -1..=1 {
                    for dj in -1..=1 {
                        cells.insert((i + di, j + dj));
                    }
                }
            }
            let mut segments: Vec<(u32, u32)> = cells.iter().filter_map(|c| beside_cells.get(c)).flatten().copied().collect();
            segments.sort_unstable();
            segments.dedup();
            let mut out: Vec<Branch> = Vec::new();
            let mut last: Option<(u32, u32)> = None;
            for (w, s) in segments {
                let way = &ways[w as usize];
                if own.contains(&way.id) {
                    continue;
                }
                let Kind::Road { described, .. } = &way.kind else { continue };
                let (a, b) = (way.points[s as usize], way.points[s as usize + 1]);
                let (pa, pb) = (plane(a), plane(b));
                if !(near_axis(pa) || near_axis(pb) || near_axis((pa + pb) / 2.0)) {
                    continue;
                }
                match (last, out.last_mut()) {
                    (Some((lw, ls)), Some(piece)) if lw == w && ls + 1 == s => piece.axis.push([b.0, b.1]),
                    _ => out.push(Branch {
                        station: axis.locate(a.0.to_radians(), a.1.to_radians()).0,
                        way: way.id,
                        class: described.class.name().to_string(),
                        width: described.width,
                        axis: vec![[a.0, a.1], [b.0, b.1]],
                    }),
                }
                last = Some((w, s));
            }
            out
        };
        // The ground under each way at the mapped ends, at its offset.
        let mut deck_ways = deck.ways.clone();
        for way in &mut deck_ways {
            way.stations = [way.stations[0] + lead, way.stations[1] + lead];
            let at_offset = |station: f64| {
                let g = axis.position(station, way.offset);
                height(g.lat.to_degrees(), g.lon.to_degrees())
            };
            way.ground = [at_offset(mapped[0])?, at_offset(mapped[1])?];
        }

        // Ends: on the ground, or on another deck in the air.
        let end = |node: i64, station: f64| -> Result<End, String> {
            let others: Vec<usize> = (0..decks.len()).filter(|&m| m != n && deck_nodes[m].contains(&node)).collect();
            let on_ground = ground_touch.contains(&node);
            match others.first() {
                Some(&m) if !on_ground => {
                    let g = axis.position(station, 0.0);
                    let (s, _) = decks[m].axis.locate(g.lat, g.lon);
                    Ok(End::Deck { span: id_of[m], station: s.clamp(0.0, self::length(&decks[m])) })
                }
                _ => {
                    let (lat, lon) = at(station);
                    Ok(End::Ground { height: height(lat, lon)? })
                }
            }
        };
        let ends = [end(deck.nodes[0], mapped[0])?, end(deck.nodes[deck.nodes.len() - 1], mapped[1])?];

        // What passes under, in a plane tangent at the deck's middle.
        let (lat0, lon0) = at(length / 2.0);
        let scale = road::dimensions::metres_per_degree(lat0);
        let plane = |(lat, lon): (f64, f64)| [(lon - lon0) * scale[0], (lat - lat0) * scale[1]];
        let mine: Vec<[f64; 2]> = full.iter().map(|&p| plane(p)).collect();
        let mut crossings = Vec::new();
        // Every place a segment crosses the axis: an axis that runs on
        // past junctions may pass under the same road twice.
        let crossed = |line: &[(f64, f64)], segment: usize, width: f64| -> Vec<(f64, f64, (f64, f64))> {
            let (c, d) = (plane(line[segment]), plane(line[segment + 1]));
            let mut out = Vec::new();
            for (k, pair) in mine.windows(2).enumerate() {
                if let Some((t, u)) = intersect(pair[0], pair[1], c, d) {
                    let p = (line[segment].0 + (line[segment + 1].0 - line[segment].0) * u, line[segment].1 + (line[segment + 1].1 - line[segment].1) * u);
                    // On the segment of the axis crossed, not the nearest:
                    // an axis may pass near the same place twice.
                    let station = axis.along(k, t);
                    let along = [pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]];
                    let across = [d[0] - c[0], d[1] - c[1]];
                    let sine = ((along[0] * across[1] - along[1] * across[0]) / (along[0].hypot(along[1]) * across[0].hypot(across[1])).max(1e-9)).abs();
                    out.push((station, (width / 2.0) / sine.max(0.2), p));
                }
            }
            out
        };
        for (l, s) in on_ground.near(&full) {
            let way = &ways[ground_ways[l as usize]];
            if approach_ids.contains(&way.id) {
                continue;
            }
            let (what, width) = match &way.kind {
                Kind::Road { described, .. } => (described.class.name().to_string(), described.width),
                Kind::Water { what, width } => (what.clone(), *width),
                Kind::Buried | Kind::Support | Kind::CableDeck => continue,
            };
            // A way that meets the deck or its approaches at a node there
            // joins it, and does not pass under; elsewhere it may.
            let s = s as usize;
            let joins = |p: (f64, f64)| {
                [s, s + 1].iter().any(|&k| {
                    let (a, b) = (plane(p), plane(way.points[k]));
                    connected.contains(&way.nodes[k]) && (a[0] - b[0]).hypot(a[1] - b[1]) < JOINED
                })
            };
            for (station, reach, p) in crossed(&way.points, s, width).into_iter().filter(|c| c.0 > 0.5 && c.0 < length - 0.5 && !joins(c.2)) {
                crossings.push(Crossing { station, reach, way: way.id, what: what.clone(), under: Under::Ground { height: height(p.0, p.1)? } });
            }
        }
        for (m, s) in on_decks.near(&full) {
            let m = m as usize;
            if m == n || decks[m].nodes.iter().any(|node| connected.contains(node)) {
                continue;
            }
            let other = &decks[m];
            for (station, reach, p) in crossed(&other.points, s as usize, other.described.width).into_iter().filter(|c| c.0 > 0.5 && c.0 < length - 0.5) {
                let (there, _) = other.axis.locate(p.0.to_radians(), p.1.to_radians());
                // The layers of the two ways that cross there: a deck of
                // several ways may change layer along its length.
                let layer_at = |deck: &Deck, at: f64| deck.ways.iter().find(|w| w.stations[0] - 0.5 <= at && at <= w.stations[1] + 0.5).map_or(deck.layer, way_layer);
                if layer_at(other, there) >= layer_at(deck, station - lead) {
                    continue;
                }
                crossings.push(Crossing {
                    station,
                    reach,
                    way: ways[other.chain.ways[0].0].id,
                    what: format!("deck of {}", other.described.class.name()),
                    under: Under::Deck { span: id_of[m], station: there.clamp(0.0, self::length(other)) },
                });
            }
        }
        crossings.sort_by(|a, b| a.station.total_cmp(&b.station));
        crossings.dedup_by(|b, a| a.way == b.way && (a.station - b.station).abs() < 1.0);

        // The deck's own heights, where lidar has them.
        let surveyed: Vec<[f64; 2]> = if covered.iter().any(|c| deck.points.iter().any(|&(lat, lon)| lat >= c.south && lat <= c.north && lon >= c.west && lon <= c.east)) {
            let mapped_ground: Vec<f64> = vec![ground[(mapped[0] / step) as usize], ground[((mapped[1] / step) as usize).min(ground.len() - 1)]];
            surveyed(deck, &deck_returns, &returns_grid, &mapped_ground, step, mapped_length).into_iter().map(|[s, h]| [s + lead, h]).collect()
        } else {
            Vec::new()
        };

        Ok(Span {
            id: id_of[n],
            name: ways[deck.chain.ways[0].0].name.clone(),
            ways: deck_ways,
            layer: deck.layer,
            structure: {
                let first = &deck.ways[0].tags;
                first
                    .get("bridge:structure")
                    .cloned()
                    .or_else(|| ways[deck.chain.ways[0].0].road().and(match &ways[deck.chain.ways[0].0].kind {
                        Kind::Road { tags, .. } => tags.get("bridge").filter(|b| b.as_str() != "yes").cloned(),
                        _ => None,
                    }))
            },
            suspended: vec![],
            supports: vec![],
            truss_range: None,
            truss_offsets: vec![],
            axis: full.iter().map(|&(lat, lon)| [lat, lon]).collect(),
            length,
            mapped,
            approaches: [before_ways.clone(), after_ways.clone()],
            surfaces: [followed[0].surface.clone(), followed[1].surface.clone()],
            branches,
            beside,
            ends,
            ground,
            crossings,
            surveyed,
            profile_source: None,
            girder_runs: vec![],
            lamp_posts: vec![],
            floor: None,
            inventory: None,
        })
    });
    let mut spans: Vec<Span> = measured.into_iter().collect::<Result<_, String>>()?;

    laps::lap("each deck measured");
    // The inventory's records, each to the deck it agrees with best.
    let mut candidates: Vec<(f64, usize, usize, f64, String)> = Vec::new();
    let mut by_cell: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (n, span) in spans.iter().enumerate() {
        let mut cells: Vec<(i32, i32)> = span.axis.iter().map(|p| ((p[0] / 0.005).floor() as i32, (p[1] / 0.005).floor() as i32)).collect();
        cells.sort();
        cells.dedup();
        for c in cells {
            by_cell.entry(c).or_default().push(n);
        }
    }
    for (r, (record, _, _)) in records.iter().enumerate() {
        let c = ((record.lat / 0.005).floor() as i32, (record.lon / 0.005).floor() as i32);
        let mut near: Vec<usize> = (-1..=1).flat_map(|i| (-1..=1).map(move |j| (c.0 + i, c.1 + j))).flat_map(|c| by_cell.get(&c).cloned().unwrap_or_default()).collect();
        near.sort();
        near.dedup();
        for n in near {
            let deck = &decks[n];
            let span = &spans[n];
            let (station, offset) = deck.axis.locate(record.lat.to_radians(), record.lon.to_radians());
            let mapped_length = span.mapped[1] - span.mapped[0];
            let beyond = (-station).max(station - mapped_length).max(0.0);
            let distance = offset.hypot(beyond);
            if distance > 150.0 || record.structure_length <= 0.0 {
                continue;
            }
            // The inventory is of highway bridges: a railway's or a
            // path's deck is none of its.
            let carries = decks[n].described.class;
            if carries.is_railway() || matches!(carries, Class::Footway | Class::Cycleway | Class::Path) {
                continue;
            }
            let ratio = mapped_length / record.structure_length;
            let mut names: Vec<&str> = span.ways.iter().flat_map(|w| [w.tags.get("name"), w.tags.get("ref")]).flatten().map(|s| s.as_str()).collect();
            names.dedup();
            let route = agree(&record.facility_carried, &names);
            // A map's bridge often takes in some of its approaches: by as
            // much again where the record names its route.
            let (low, high) = if route { (0.4, 2.5) } else { (0.5, 2.0) };
            if !(low..=high).contains(&ratio) {
                continue;
            }
            // A deck with a name the record's route does not agree with
            // is likelier another's.
            let against = !route && !names.is_empty();
            let score = distance / 50.0 + 3.0 * ratio.ln().abs() - if route { 2.0 } else { 0.0 } + if against { 1.5 } else { 0.0 };
            let why = format!(
                "{distance:.0} m from the axis; {:.1} m long, the map's deck {:.1} m{}",
                record.structure_length,
                mapped_length,
                if route { format!("; carries {:?}, as the map's {:?}", record.facility_carried, names) } else { String::new() }
            );
            candidates.push((score, n, r, distance, why));
        }
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut used: HashMap<usize, Vec<usize>> = HashMap::new();
    for (_, n, r, distance, why) in candidates {
        if spans[n].inventory.is_some() {
            continue;
        }
        // A record may be shared by two carriageways side by side, each
        // a deck of its own.
        let others = used.entry(r).or_default();
        let twin = |m: usize| {
            let (a, b) = (&decks[n], &decks[m]);
            let g = a.axis.position(length(a) / 2.0, 0.0);
            let (_, offset) = b.axis.locate(g.lat, g.lon);
            offset.abs() < 40.0 && (length(a) - length(b)).abs() < 0.3 * length(a).max(length(b))
        };
        if others.len() >= 2 || (others.len() == 1 && !twin(others[0])) {
            continue;
        }
        others.push(n);
        let (record, clearance, reference) = &records[r];
        spans[n].inventory = Some(Matched { record: record.clone(), distance, why, under_clearance: *clearance, under_reference: reference.clone() });
    }
    #[derive(serde::Deserialize)]
    struct ThroughTruss {
        range: [[f64; 2]; 2],
        centreline: Vec<[f64; 2]>,
        piers: Vec<[f64; 2]>,
        paved_width: f64,
        width: f64,
        depth: f64,
    }
    #[derive(serde::Deserialize)]
    struct DeckProfile {
        through_truss: Option<ThroughTruss>,
        // Stations in this file start at the first mapped bridge node.
        #[serde(default)]
        girder_runs: Vec<landmark::span::GirderRun>,
        #[serde(default)]
        lamp_posts: Vec<landmark::girder::Pole>,
        ways: Vec<i64>,
        profile: Vec<[f64; 3]>,
        #[serde(default)]
        portals: Vec<[f64; 3]>,
        lower_way: Option<i64>,
        #[serde(default)]
        deck_separation: f64,
        source: Option<String>,
        #[serde(default)]
        way_offsets: std::collections::BTreeMap<i64, f64>,
    }
    for path in given.profiles {
        let measured: DeckProfile = serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?).map_err(|e|e.to_string())?;
        for span in spans.iter_mut().filter(|span|span.ways.iter().any(|w|measured.ways.contains(&w.id) || Some(w.id) == measured.lower_way)) {
            let axis = Axis::new(&span.axis.iter().map(|p|Geodetic::from_degrees(p[0],p[1],0.)).collect::<Vec<_>>(),0.);
            if let Some(truss) = &measured.through_truss {
                if !span.inventory.as_ref().is_some_and(|m| m.record.main.design_code == "10") {
                    return Err(format!("through-truss survey on deck {} without NBI type 10", span.id));
                }
                let station = |p: [f64; 2]| axis.locate(p[0].to_radians(), p[1].to_radians()).0;
                let mut range = truss.range.map(station);
                range.sort_by(f64::total_cmp);
                span.truss_range = Some(range);
                span.truss_offsets = truss.centreline.iter().map(|p| {
                    let (s, offset) = axis.locate(p[0].to_radians(), p[1].to_radians());
                    [s, offset]
                }).collect();
                span.truss_offsets.extend(span.mapped.map(|s| [s, 0.]));
                span.truss_offsets.sort_by(|a, b| a[0].total_cmp(&b[0]));
                span.supports = truss.piers.iter().copied().map(station).collect();
                span.supports.sort_by(f64::total_cmp);
                span.floor = Some(landmark::span::Floor {
                    width: truss.width,
                    paved_width: truss.paved_width,
                    depth: truss.depth,
                    source: "Caltrans through-truss roadway and portal, lidar surface and charted channel soffit".into(),
                });
            }
            let drop = if span.ways.iter().any(|w| Some(w.id) == measured.lower_way) { measured.deck_separation } else { 0. };
            let offset = span.ways.iter().find_map(|w| measured.way_offsets.get(&w.id)).copied().unwrap_or(0.);
            span.lamp_posts = measured.lamp_posts.clone();
            for pole in &mut span.lamp_posts {
                pole.station += span.mapped[0];
            }
            span.girder_runs = measured.girder_runs.clone();
            for run in &mut span.girder_runs {
                run.stations = run.stations.map(|s| s + span.mapped[0]);
            }
            span.profile_source = measured.source.clone();
            span.surveyed = measured.profile.iter().filter_map(|&[lat,lon,h]| {
                let (s,_) = axis.locate(lat.to_radians(),lon.to_radians());
                (span.mapped[0]<=s && s<=span.mapped[1]).then_some([s,h - drop + offset])
            }).collect();
            for &[lat, lon, height] in &measured.portals {
                let g = Geodetic::from_degrees(lat, lon, 0.);
                for (i, &s) in span.mapped.iter().enumerate() {
                    if geodesy::to_ecef(g).distance(geodesy::to_ecef(axis.position(s, 0.))) < 1.0 {
                        span.ends[i] = End::Portal { height: height - drop };
                        span.surveyed.push([s, height - drop]);
                    }
                }
            }
            span.surveyed.sort_by(|a,b|a[0].total_cmp(&b[0]));
        }
    }
    // The deck outline often carries the structure tag even when the
    // road on it does not. Match by footprint so the parallel truss
    // across the same water keeps its own supports.
    let outlines: Vec<_> = ways.iter().filter(|w| matches!(w.kind, Kind::CableDeck) && w.nodes.first()==w.nodes.last()).collect();
    let supports: Vec<_> = ways.iter().filter(|w| matches!(w.kind, Kind::Support)).collect();
    #[derive(serde::Deserialize)]
    struct Floor {
        deck: i64,
        width: f64,
        paved_width: f64,
        depth: f64,
    }
    #[derive(serde::Deserialize)]
    struct Published {
        #[serde(default)] floors: Vec<Floor>,
        #[serde(default)] floor_source: String,
        outlines: Vec<i64>,
        pylons: Vec<i64>,
        forward: String,
        end_spans_m: [f64;2],
    }
    let published: Vec<Published> = match given.cable_spans {
        Some(path) => serde_json::from_slice(&std::fs::read(path).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?,
        None=>vec![],
    };
    let centre = |w: &Mapped| {
        let points=&w.points[..w.points.len()-1];
        let n=points.len() as f64;
        (points.iter().map(|p|p.0).sum::<f64>()/n,points.iter().map(|p|p.1).sum::<f64>()/n)
    };
    for (span, deck) in spans.iter_mut().zip(&decks) {
        for layout in &published {
            if let Some(floor) = layout.floors.iter().find(|floor| floor.deck == span.id) {
                span.floor = Some(landmark::span::Floor {
                    width: floor.width, paved_width: floor.paved_width, depth: floor.depth,
                    source: layout.floor_source.clone(),
                });
            }
        }
        let bounds = |points: &[[f64;2]]| points.iter().fold([90f64,180f64,-90f64,-180f64], |b,p| [b[0].min(p[0]),b[1].min(p[1]),b[2].max(p[0]),b[3].max(p[1])]);
        let b = bounds(&span.axis);
        let near: Vec<_> = outlines.iter().copied().filter(|w| w.points.iter().any(|&(lat,lon)| lat>=b[0]-0.001 && lat<=b[2]+0.001 && lon>=b[1]-0.001 && lon<=b[3]+0.001)).collect();
        if !near.is_empty() { span.suspended = cable_intervals(span,&near); }
        // Discard transverse crossings: a deck must run along the
        // cable-supported structure, not merely cross its width.
        span.suspended.retain(|r| r[1]-r[0] > deck.described.width*2.);
        if span.suspended.is_empty() {
            span.suspended.extend(span.ways.iter().filter(|w| w.tags.get("bridge:structure").is_some_and(|t| cable(t))).map(|w| w.stations));
            if span.suspended.is_empty() && let Some(m)=&span.inventory && matches!(m.record.main.design_code.as_str(),"13" | "14") {
                // Item 48 supplies length but not station. Without a
                // mapped outline the invented piers are withheld across
                // the matched structure rather than guessed in a channel.
                span.suspended.push(span.mapped);
            }
        }
        if span.suspended.is_empty() {continue}
        let axis = Axis::new(&span.axis.iter().map(|p| Geodetic::from_degrees(p[0],p[1],0.)).collect::<Vec<_>>(),0.);
        // Use the published side spans when the mapped outline also
        // includes a skyway. Their station on *this* carriageway is
        // measured from mapped pylons, for paths and reverse ways too.
        if let Some(layout)=published.iter().find(|l|near.iter().any(|w|l.outlines.contains(&w.id) && !cable_intervals(span,&[*w]).is_empty())) {
            let mut stations=Vec::new();
            for id in &layout.pylons {
                let w=ways.binary_search_by_key(id,|w|w.id).map_err(|_|format!("missing mapped pylon {id}"))?;
                let (lat,lon)=centre(&ways[w]);
                let (station,offset)=axis.locate(lat.to_radians(),lon.to_radians());
                // A connecting ramp can cross the same footprint on
                // another alignment. Its axis never reaches a pylon.
                if offset.abs()<=75. { stations.push(station); }
            }
            if stations.len()!=layout.pylons.len() {span.suspended.clear();continue}
            let first=axis.position(stations[0]-1.,0.);
            let last=axis.position(stations[0]+1.,0.);
            let sign=match layout.forward.as_str() {
                "east"=>(last.lon-first.lon).signum(),
                "north"=>(last.lat-first.lat).signum(),
                _=>return Err("unknown bridge station direction".into()),
            };
            let a=stations[0]-sign*layout.end_spans_m[0];
            let b=stations[stations.len()-1]+sign*layout.end_spans_m[1];
            for r in &mut span.suspended {
                r[0]=r[0].max(a.min(b));
                r[1]=r[1].min(a.max(b));
            }
            span.suspended.retain(|r|r[1]-r[0]>1.);
            // Where the tower stands between two carriageways, its
            // footprint need not intersect either road centreline.
            span.supports.extend(stations.into_iter().filter(|s|span.suspended.iter().any(|r|r[0]<=*s && *s<=r[1])));
        }
        for w in &supports {
            if !w.points.iter().any(|&(lat,lon)| lat>=b[0]-0.001 && lat<=b[2]+0.001 && lon>=b[1]-0.001 && lon<=b[3]+0.001) { continue; }
            let projected: Vec<_> = w.points.iter().map(|&(lat,lon)| axis.locate(lat.to_radians(),lon.to_radians())).collect();
            let extent = projected.iter().fold([f64::INFINITY,f64::INFINITY,f64::NEG_INFINITY,f64::NEG_INFINITY],|b,p|[b[0].min(p.0),b[1].min(p.1),b[2].max(p.0),b[3].max(p.1)]);
            let station=(extent[0]+extent[2])/2.;
            if extent[1]<=0. && extent[3]>=0. && span.suspended.iter().any(|r| r[0]<=station && station<=r[1]) {span.supports.push(station);}
        }
        span.supports.sort_by(f64::total_cmp);
        span.supports.dedup_by(|a,b| (*a-*b).abs()<3.);
        // Where the NBI locates only the crossing, its longest span
        // cannot fix an unknown tower station. Check a surveyed pair
        // against item 48 rather than invent a tower at the record point.
        if let Some(m)=&span.inventory && matches!(m.record.main.design_code.as_str(),"13"|"14") && m.record.max_span>0. {
            let closest=span.supports.windows(2).map(|p|p[1]-p[0]).min_by(|a,b|(a-m.record.max_span).abs().total_cmp(&(b-m.record.max_span).abs()));
            if let Some(gap)=closest { notes.push(format!("deck {}: measured supports {gap:.1} m apart; NBI item 48 {:.1} m",span.id,m.record.max_span)); }
        }
    }
    notes.push(format!("{} decks with a record of the inventory", spans.iter().filter(|s| s.inventory.is_some()).count()));
    notes.push(format!("{} decks with heights from lidar", spans.iter().filter(|s| !s.surveyed.is_empty() && s.profile_source.is_none()).count()));

    spans.sort_by_key(|s| s.id);
    Ok((
        Spans {
            format: FORMAT,
            attribution: vec![given.attribution],
            jurisdiction: given.jurisdiction.code().to_string(),
            snapshot: given.snapshot,
            inventory_year: given.year,
            survey: given.survey,
            step,
            spans,
        },
        notes,
    ))
}

/// The cells of the returns' grid a deck's own returns are looked for
/// in: those at its points and every 20 m of its axis, and the cells
/// around each. The lidar is read only where these are (`measure`).
fn survey_cells(deck: &Deck, length: f64) -> Vec<(i32, i32)> {
    let count = (length / 20.0).ceil() as usize;
    // Between points far apart, the cells along.
    let along = (0..=count).map(|k| {
        let g = deck.axis.position(length * k as f64 / count.max(1) as f64, 0.0);
        (g.lat.to_degrees(), g.lon.to_degrees())
    });
    deck.points
        .iter()
        .copied()
        .chain(along)
        .flat_map(|(lat, lon)| {
            let c = seg_cell(lat, lon);
            (-1..=1).flat_map(move |i| (-1..=1).map(move |j| (c.0 + i, c.1 + j)))
        })
        .collect()
}

/// The deck's heights on its axis every `step` metres where returns
/// classified as bridge deck have it: the median of those within a step
/// along and the deck's half width across, of the cluster nearest the
/// straight line between the ground at its ends; heights that stray
/// more than a metre from their neighbours' are another deck's, above
/// or below, and are left out. Fewer than a third of the stations, and
/// none are kept: the survey does not have this deck.
fn surveyed(deck: &Deck, returns: &[lidar::Return], grid: &HashMap<(i32, i32), Vec<u32>>, ground: &[f64], step: f64, length: f64) -> Vec<[f64; 2]> {
    let half = deck.described.width / 2.0;
    let mut near: Vec<u32> = survey_cells(deck, length).into_iter().flat_map(|cell| grid.get(&cell).into_iter().flatten().copied()).collect();
    near.sort_unstable();
    near.dedup();
    let bins = (length / step).floor() as usize + 1;
    let mut binned: Vec<Vec<f64>> = vec![Vec::new(); bins];
    for &r in &near {
        let r = &returns[r as usize];
        let (station, offset) = deck.axis.locate(r.lat, r.lon);
        if offset.abs() > half || station < -step / 2.0 || station > length + step / 2.0 {
            continue;
        }
        let k = ((station / step).round().max(0.0) as usize).min(bins - 1);
        binned[k].push(r.height);
    }
    let (first, last) = (ground[0], ground[ground.len() - 1]);
    let mut picked: Vec<Option<f64>> = binned
        .iter()
        .enumerate()
        .map(|(k, heights)| {
            if heights.len() < 8 {
                return None;
            }
            let mut h = heights.clone();
            h.sort_by(f64::total_cmp);
            let mut clusters: Vec<Vec<f64>> = vec![vec![h[0]]];
            for pair in h.windows(2) {
                if pair[1] - pair[0] > 1.0 {
                    clusters.push(Vec::new());
                }
                clusters.last_mut().unwrap().push(pair[1]);
            }
            let expected = first + (last - first) * (k as f64 * step / length.max(1e-9)).min(1.0);
            clusters
                .into_iter()
                .filter(|c| c.len() >= 6)
                .map(|c| c[c.len() / 2])
                .min_by(|a, b| (a - expected).abs().total_cmp(&(b - expected).abs()))
        })
        .collect();
    // Against their neighbours.
    let snapshot = picked.clone();
    for k in 0..picked.len() {
        let Some(h) = snapshot[k] else { continue };
        let around: Vec<f64> = (k.saturating_sub(3)..(k + 4).min(snapshot.len())).filter(|&m| m != k).filter_map(|m| snapshot[m]).collect();
        if around.len() >= 2 {
            let mut a = around.clone();
            a.sort_by(f64::total_cmp);
            if (h - a[a.len() / 2]).abs() > 1.0 {
                picked[k] = None;
            }
        }
    }
    let kept: Vec<[f64; 2]> = picked.iter().enumerate().filter_map(|(k, h)| Some([(k as f64 * step).min(length), (*h)?])).collect();
    if (kept.len() as f64) < bins as f64 / 3.0 {
        return Vec::new();
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_cross_where_they_do() {
        assert_eq!(intersect([0.0, 0.0], [10.0, 0.0], [5.0, -5.0], [5.0, 5.0]), Some((0.5, 0.5)));
        assert_eq!(intersect([0.0, 0.0], [10.0, 0.0], [11.0, -5.0], [11.0, 5.0]), None);
    }

    /// A deck 100 m long at 10 m, under another deck at 17 m between
    /// 40 and 55 m along it: the survey's returns give the first its
    /// height, and those of the deck above are told from its own.
    #[test]
    fn a_deck_s_heights_are_its_own_returns() {
        let described = rules::describe(&|k| (k == "highway").then_some("primary"), Jurisdiction::UsCa).unwrap().unwrap();
        let points: Vec<(f64, f64)> = (0..=10).map(|k| (37.45, -122.12 + k as f64 * 10.0 / 88_200.0)).collect();
        let deck = Deck {
            chain: Chain { ways: Vec::new() },
            axis: axis_of(&points),
            nodes: (0..=10).collect(),
            points: points.clone(),
            layer: 1,
            described,
            ways: Vec::new(),
            absorbed: Vec::new(),
            alive: true,
        };
        let length = deck.axis.last();
        let mut returns = Vec::new();
        for k in 0..2000 {
            let along = (k % 400) as f64 * length / 400.0;
            let across = ((k / 400) as f64 - 2.0) * 1.5;
            let g = deck.axis.position(along, across);
            returns.push(lidar::Return { lat: g.lat, lon: g.lon, height: 10.0 + 0.01 * ((k * 7) % 5) as f64, class: lidar::class::BRIDGE_DECK, intensity: 0, single: true });
            if (40.0..55.0).contains(&along) {
                returns.push(lidar::Return { lat: g.lat, lon: g.lon, height: 17.0, class: lidar::class::BRIDGE_DECK, intensity: 0, single: true });
            }
        }
        let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (n, r) in returns.iter().enumerate() {
            grid.entry(seg_cell(r.lat.to_degrees(), r.lon.to_degrees())).or_default().push(n as u32);
        }
        let heights = surveyed(&deck, &returns, &grid, &[9.0, 9.0], 5.0, length);
        assert!(heights.len() >= 19, "{heights:?}");
        assert!(heights.iter().all(|h| (h[1] - 10.02).abs() < 0.05), "{heights:?}");
        // With no returns, nothing.
        assert!(surveyed(&deck, &[], &HashMap::new(), &[9.0, 9.0], 5.0, length).is_empty());
    }

    #[test]
    fn routes_agree_by_number_and_streets_by_name() {
        assert!(agree("SB US HIGHWAY 101", &["US 101"]));
        assert!(agree("STATE ROUTE 84", &["CA 84"]));
        assert!(!agree("STATE ROUTE 84", &["US 101"]));
        assert!(agree("EMBARCADERO ROAD", &["Embarcadero Road"]));
        assert!(!agree("OREGON EXPRESSWAY", &["Embarcadero Road"]));
    }
}
