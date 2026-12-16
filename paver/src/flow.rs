//! The flow of vehicles where a carriageway splits into parallel ways
//! and joins again: a toll plaza's lanes, a weigh station, a collector
//! beside an express carriageway, a braid of ramps. A way's volume is a
//! lane's (`road::traffic::volume`) times its lanes, so each branch of
//! such a split would carry a whole carriageway's worth, and the
//! branches together more than arrives. Here the flow that arrives at
//! the split is shared among the ways that leave it, by their lanes'
//! volumes, through to the join. No way carries more than its own
//! volume, and no branch more than arrives.
//!
//! # Splits and joins
//!
//! The network is directed: a one-way way from its first node to its
//! last. A split is a node with two or more ways leaving it. Its join
//! is the nearest node that two or more of its branches reach within
//! `REACH` m, along ways of the split's class or that class's links
//! (`family`). So an exit ramp that comes back through a primary road
//! and an entry ramp is not a branch: traffic leaves the freeway there.
//! The ways between the split and the join are the bundle. A bundle
//! with a way of two-way traffic, or with a loop, is left as it is.
//!
//! # Sharing
//!
//! In the order of the bundle's nodes, each node's arriving flow is the
//! flow of the bundle's ways into it, and of every other way into it at
//! its own volume; for the split, every way into it at its own volume.
//! Each of the bundle's ways that leaves a node takes the share of that
//! flow that its volume is of all the bundle's ways' that leave it, and
//! no more than its own volume. A way that leaves the bundle, as an
//! exit, keeps its own volume, as at every other exit of the network.
//! A way is an edge from each of its junctions to the next. Each such
//! piece keeps the least of its shares in every bundle (`Shares`), so a
//! way that a branch leaves from inside has a volume before the branch
//! and another after it.

use std::collections::{BTreeMap, HashMap, HashSet};

use road::class::Class;
use road::traffic;

use crate::osm::{Way, length};

/// How far a split's branches are followed to their join, m: a toll
/// plaza's spread and a collector's length are well inside it. Chosen.
const REACH: f64 = 4_000.0;

/// The most that may leave a node for what arrives: a step of the byte a
/// volume is kept in (`traffic::volume_byte`), 2^(1/16), as what arrives
/// may round down by half a step and what leaves up by half a step.
pub const OVER: f64 = 1.044_273_782_427_413_8;

/// How far behind a way that begins at no other way the node it is
/// joined to may be, m: a toll plaza's booths are within it. Chosen.
const GAP: f64 = 200.0;

/// The most that a gap's way and the way it is joined to may differ
/// in direction, degrees. Chosen.
const GAP_TURN: f64 = 45.0;

/// How many times the bundles are passed through at most.
const PASSES: usize = 16;

/// How many ways a search of a split follows at most.
const MOST_WAYS: usize = 400;

/// What a way of the network is to the flow.
struct Edge {
    way: usize,
    from: i64,
    to: i64,
    /// The indices of its first and last points in the way's.
    span: (usize, usize),
    /// Vehicles a day at a lane's volume.
    volume: f64,
    metres: f64,
}

/// The classes a split's branches may go through.
fn family(class: Class) -> [Class; 2] {
    match class {
        Class::Motorway | Class::Ramp => [Class::Motorway, Class::Ramp],
        Class::Trunk => [Class::Trunk, Class::Link],
        _ => [Class::Primary, Class::Link],
    }
}

/// The share of its volume of each stretch of a way between two of its
/// nodes, by the nodes in the way's direction: only those under 1. A
/// way's pieces from a junction to the next may have different shares.
pub type Shares = HashMap<(i64, i64), f64>;

/// A node where more leaves than arrives: its place and the ratio.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default)]
pub struct Excess {
    pub node: i64,
    pub lat: f64,
    pub lon: f64,
    pub leaving: f64,
    pub arriving: f64,
}

/// What the build found: `<name>.report.json`'s `flow`.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default)]
pub struct Summary {
    /// Splits with a join, and the ways shared.
    pub bundles: usize,
    /// The ways that begin at no other way, and those of them joined to
    /// a node behind them (`GAP`).
    pub loose: usize,
    pub gaps: usize,
    pub shared_ways: usize,
    /// The nodes of bundles where more leaves than arrives by more than
    /// a step of the volume's byte (`OVER`), before sharing and after;
    /// and the ten where most leaves for what arrives, over or not.
    pub over_before: usize,
    pub over_after: usize,
    pub worst_before: Vec<Excess>,
    pub worst_after: Vec<Excess>,
    /// Each bundle's split, with what leaves it before sharing.
    pub splits: Vec<Excess>,
}

/// The shares of the ways with traffic among `ways`, the mapped ways
/// with their nodes, and what was found. `ways_at` is how many mapped
/// ways of any class have each node.
pub fn share(ways: &[&Way], ways_at: &HashMap<i64, usize>) -> (Shares, Summary) {
    // A way is an edge from each of its junctions to the next: its
    // ends, and each node of it that another way with traffic has.
    let mut traffic_at: HashMap<i64, usize> = HashMap::new();
    for way in ways {
        let nodes: HashSet<i64> = way.nodes.iter().copied().collect();
        for node in nodes {
            *traffic_at.entry(node).or_default() += 1;
        }
    }
    let mut edges: Vec<Edge> = Vec::new();
    for (n, w) in ways.iter().enumerate() {
        if w.nodes.len() < 2 || w.nodes.len() != w.points.len() {
            continue;
        }
        let Some(lane) = traffic::volume(w.described.class, w.tags.urban) else { continue };
        let lanes = if w.described.one_way { w.described.lanes.max(1) } else { (w.described.lanes / 2).max(1) };
        let last = w.nodes.len() - 1;
        let mut from = 0;
        for i in 1..=last {
            if i == last || traffic_at[&w.nodes[i]] > 1 {
                let metres = length(&w.points[from..=i]);
                edges.push(Edge { way: n, from: w.nodes[from], to: w.nodes[i], span: (from, i), volume: lane * lanes as f64, metres });
                from = i;
            }
        }
    }
    let (loose, gaps) = join_gaps(ways, ways_at, &mut edges);
    let mut leaving: HashMap<i64, Vec<usize>> = HashMap::new();
    let mut arriving: HashMap<i64, Vec<usize>> = HashMap::new();
    for (e, edge) in edges.iter().enumerate() {
        if ways[edge.way].described.one_way {
            leaving.entry(edge.from).or_default().push(e);
            arriving.entry(edge.to).or_default().push(e);
        }
    }
    let one_way = |e: usize| ways[edges[e].way].described.one_way;
    let mut splits: Vec<i64> = leaving.iter().filter(|(_, out)| out.len() >= 2).map(|(&n, _)| n).collect();
    splits.sort_unstable();

    let mut factor: HashMap<usize, f64> = HashMap::new();
    let mut bundles = Vec::new();
    let mut found = Vec::new();
    for split in splits {
        let Some(into) = arriving.get(&split) else { continue };
        let allowed = family(ways[edges[into[0]].way].described.class);
        let fits = |e: usize| one_way(e) && allowed.contains(&ways[edges[e].way].described.class);
        // Each branch's reach: the nodes it comes to and how far.
        let branches: Vec<usize> = leaving[&split].iter().copied().filter(|&e| fits(e)).collect();
        if branches.len() < 2 {
            continue;
        }
        let reach = |first: usize| {
            let mut far: HashMap<i64, f64> = HashMap::new();
            let mut queue = vec![(edges[first].to, edges[first].metres)];
            let mut followed = 0;
            while let Some((node, at)) = queue.pop() {
                if at > REACH || far.get(&node).is_some_and(|&d| d <= at) || node == split {
                    continue;
                }
                far.insert(node, at);
                followed += 1;
                if followed > MOST_WAYS {
                    break;
                }
                for &e in leaving.get(&node).map_or(&[][..], Vec::as_slice) {
                    if fits(e) {
                        queue.push((edges[e].to, at + edges[e].metres));
                    }
                }
            }
            far
        };
        let reached: Vec<HashMap<i64, f64>> = branches.iter().map(|&b| reach(b)).collect();
        // The join: reached by two branches or more, nearest by the
        // farther of them.
        let mut join: Option<(f64, i64)> = None;
        let mut nodes: BTreeMap<i64, Vec<f64>> = BTreeMap::new();
        for far in &reached {
            for (&node, &d) in far {
                nodes.entry(node).or_default().push(d);
            }
        }
        for (&node, ds) in &nodes {
            if ds.len() >= 2 {
                let mut ds = ds.clone();
                ds.sort_by(f64::total_cmp);
                let d = ds[1];
                if join.is_none_or(|(best, _)| d < best) {
                    join = Some((d, node));
                }
            }
        }
        let Some((_, join)) = join else { continue };
        // The bundle: ways of the family on a way from the split to the
        // join, one way and no loop.
        let after: HashSet<i64> = reached.iter().flat_map(|far| far.keys().copied()).chain([split]).collect();
        let mut before: HashSet<i64> = HashSet::from([join]);
        let mut stack = vec![join];
        while let Some(node) = stack.pop() {
            for &e in arriving.get(&node).map_or(&[][..], Vec::as_slice) {
                if fits(e) && after.contains(&edges[e].from) && before.insert(edges[e].from) {
                    stack.push(edges[e].from);
                }
            }
        }
        if !before.contains(&split) {
            continue;
        }
        let inside: Vec<usize> = edges
            .iter()
            .enumerate()
            .filter(|&(e, edge)| fits(e) && before.contains(&edge.from) && before.contains(&edge.to) && edge.from != join)
            .map(|(e, _)| e)
            .collect();
        let Some(order) = sorted(split, &inside, &edges) else { continue };
        let end = ways[edges[into[0]].way].points[edges[into[0]].span.1];
        let arrived: f64 = into.iter().map(|&e| edges[e].volume).sum();
        let left: f64 = leaving[&split].iter().map(|&e| edges[e].volume).sum();
        found.push(Excess { node: split, lat: end.0, lon: end.1, leaving: left, arriving: arrived });
        bundles.push((split, join, inside, order));
    }
    // Flow through each bundle in the order of its nodes, a way from
    // outside it at its share so far, and none at more; again until no
    // share falls, as a way may be in more than one bundle. A way that
    // leaves the bundle, as an exit, keeps its volume, as at every other
    // exit.
    for _ in 0..PASSES {
        let mut fell = false;
        for (split, join, inside, order) in &bundles {
            let inside: HashSet<usize> = inside.iter().copied().collect();
            let mut flow: HashMap<usize, f64> = HashMap::new();
            for &node in order {
                if node == *join {
                    continue;
                }
                let arrived: f64 = arriving
                    .get(&node)
                    .map_or(&[][..], Vec::as_slice)
                    .iter()
                    .map(|&e| {
                        let kept = edges[e].volume * factor.get(&e).copied().unwrap_or(1.0);
                        match flow.get(&e) {
                            Some(&f) if node != *split && inside.contains(&e) => f.min(kept),
                            _ => kept,
                        }
                    })
                    .sum();
                let out: Vec<usize> = leaving.get(&node).map_or(&[][..], Vec::as_slice).iter().copied().filter(|e| inside.contains(e)).collect();
                let total: f64 = out.iter().map(|&e| edges[e].volume).sum();
                for e in out {
                    flow.insert(e, (arrived * edges[e].volume / total.max(1e-9)).min(edges[e].volume));
                }
            }
            for (&e, &f) in &flow {
                let share = f / edges[e].volume.max(1e-9);
                let entry = factor.entry(e).or_insert(1.0);
                if share < *entry - 1e-9 {
                    *entry = share;
                    fell = true;
                }
            }
        }
        if !fell {
            break;
        }
    }
    let bundles: Vec<Vec<usize>> = bundles.into_iter().map(|b| b.2).collect();

    // The ways' shares, and the excess at the bundles' nodes before and
    // after, at the volumes the tiles keep.
    let mut shares = Shares::new();
    let mut shared_ways = HashSet::new();
    for (&e, &f) in &factor {
        let (first, last) = edges[e].span;
        let w = ways[edges[e].way];
        // A gap's edge (`join_gaps`) is no stretch of the way.
        if f < 1.0 && first < last {
            shared_ways.insert(w.id);
            for k in first..last {
                let entry = shares.entry((w.nodes[k], w.nodes[k + 1])).or_insert(1.0);
                *entry = entry.min(f);
            }
        }
    }
    let kept = |e: usize, shared: bool| {
        let w = ways[edges[e].way];
        let lane = traffic::volume(w.described.class, w.tags.urban).unwrap_or(0.0) * if shared {
            let k = edges[e].span.0;
            shares.get(&(w.nodes[k], w.nodes[k + 1])).copied().unwrap_or(1.0)
        } else {
            1.0
        };
        traffic::volume_of(traffic::volume_byte(lane)) * edges[e].volume / traffic::volume(w.described.class, w.tags.urban).unwrap_or(1.0)
    };
    // At each node of a bundle, what arrives and what leaves on the
    // bundle's ways.
    let excess = |shared: bool| {
        let mut over: BTreeMap<i64, Excess> = BTreeMap::new();
        for bundle in &bundles {
            let inside: HashSet<usize> = bundle.iter().copied().collect();
            for &e in bundle {
                let node = edges[e].from;
                let arrived: f64 = arriving.get(&node).map_or(&[][..], Vec::as_slice).iter().map(|&e| kept(e, shared)).sum();
                let left: f64 = leaving.get(&node).map_or(&[][..], Vec::as_slice).iter().filter(|e| inside.contains(e)).map(|&e| kept(e, shared)).sum();
                if arrived > 0.0 && left > arrived && over.get(&node).is_none_or(|x| x.leaving / x.arriving < left / arrived) {
                    let place = ways[edges[e].way].points[edges[e].span.0];
                    over.insert(node, Excess { node, lat: place.0, lon: place.1, leaving: left, arriving: arrived });
                }
            }
        }
        let mut over: Vec<Excess> = over.into_values().collect();
        over.sort_by(|a, b| (b.leaving / b.arriving).total_cmp(&(a.leaving / a.arriving)).then(a.node.cmp(&b.node)));
        let count = over.iter().filter(|x| x.leaving > OVER * x.arriving).count();
        over.truncate(10);
        (count, over)
    };
    let (over_before, worst_before) = excess(false);
    let (over_after, worst_after) = excess(true);
    let summary = Summary { bundles: bundles.len(), loose, gaps, shared_ways: shared_ways.len(), over_before, over_after, worst_before, worst_after, splits: found };
    (shares, summary)
}

/// Joins each one-way way of the network that begins at no other way to
/// the nearest node behind it where a way of its family arrives in its
/// direction, within `GAP` m: an edge from that node to the way's first.
/// `ways_at` is how many mapped ways of any class have each node.
/// Returns how many such ways there are and how many were joined.
fn join_gaps(ways: &[&Way], ways_at: &HashMap<i64, usize>, edges: &mut Vec<Edge>) -> (usize, usize) {
    let one_way = |edge: &Edge| ways[edge.way].described.one_way;
    // A unit vector east and north along a way's points from `a` to `b`.
    let heading = |a: (f64, f64), b: (f64, f64)| {
        let east = (b.1 - a.1) * a.0.to_radians().cos();
        let north = b.0 - a.0;
        let size = east.hypot(north).max(1e-12);
        (east / size, north / size)
    };
    // The nodes where a one-way way arrives, by cells of a hundredth of
    // a degree: the node, its place, the arriving way's class and heading.
    let mut cells: HashMap<(i64, i64), Vec<(i64, (f64, f64), Class, (f64, f64))>> = HashMap::new();
    let cell = |p: (f64, f64)| ((p.0 * 100.0).floor() as i64, (p.1 * 100.0).floor() as i64);
    for edge in edges.iter().filter(|e| one_way(e)) {
        let points = &ways[edge.way].points;
        let end = points[edge.span.1];
        let towards = heading(points[edge.span.1 - 1], end);
        cells.entry(cell(end)).or_default().push((edge.to, end, ways[edge.way].described.class, towards));
    }
    let (mut loose, mut joined) = (0, Vec::new());
    for edge in edges.iter().filter(|e| one_way(e)) {
        if ways_at.get(&edge.from) != Some(&1) {
            continue;
        }
        loose += 1;
        let way = ways[edge.way];
        let start = way.points[edge.span.0];
        let towards = heading(start, way.points[edge.span.0 + 1]);
        let allowed = family(way.described.class);
        let per_degree = road::tile::metres_per_degree(start.0);
        let (y, x) = cell(start);
        let mut best: Option<(f64, i64)> = None;
        for dy in -1..=1 {
            for dx in -1..=1 {
                for &(node, at, class, arriving) in cells.get(&(y + dy, x + dx)).map_or(&[][..], Vec::as_slice) {
                    let east = (start.1 - at.1) * per_degree[0];
                    let north = (start.0 - at.0) * per_degree[1];
                    let metres = east.hypot(north);
                    let ahead = east * towards.0 + north * towards.1;
                    let turn = (arriving.0 * towards.0 + arriving.1 * towards.1).clamp(-1.0, 1.0).acos().to_degrees();
                    if node != edge.from && allowed.contains(&class) && metres <= GAP && ahead > 0.0 && turn <= GAP_TURN && best.is_none_or(|(m, _)| metres < m) {
                        best = Some((metres, node));
                    }
                }
            }
        }
        if let Some((metres, node)) = best {
            joined.push(Edge { way: edge.way, from: node, to: edge.from, span: (edge.span.0, edge.span.0), volume: edge.volume, metres });
        }
    }
    let gaps = joined.len();
    edges.extend(joined);
    (loose, gaps)
}

/// The nodes of a bundle's ways in an order where each comes after
/// every node with a way into it, from `split`; None for a loop.
fn sorted(split: i64, inside: &[usize], edges: &[Edge]) -> Option<Vec<i64>> {
    let mut into: BTreeMap<i64, usize> = BTreeMap::new();
    let mut out: HashMap<i64, Vec<i64>> = HashMap::new();
    into.entry(split).or_default();
    for &e in inside {
        *into.entry(edges[e].to).or_default() += 1;
        into.entry(edges[e].from).or_default();
        out.entry(edges[e].from).or_default().push(edges[e].to);
    }
    let mut ready: Vec<i64> = into.iter().filter(|(_, n)| **n == 0).map(|(&k, _)| k).collect();
    let mut order = Vec::with_capacity(into.len());
    while let Some(node) = ready.pop() {
        order.push(node);
        for &next in out.get(&node).map_or(&[][..], Vec::as_slice) {
            let n = into.get_mut(&next).expect("listed");
            *n -= 1;
            if *n == 0 {
                ready.push(next);
            }
        }
    }
    (order.len() == into.len() && order.first() == Some(&split)).then_some(order)
}

#[cfg(test)]
mod tests {
    use super::*;
    use road::Jurisdiction;
    use road::rules::describe;

    fn way(id: i64, tags: &[(&'static str, &'static str)], nodes: &[i64], points: &[(f64, f64)]) -> Way {
        let tag = |key: &str| tags.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
        let described = describe(&tag, Jurisdiction::UsCa).unwrap().unwrap();
        Way { id, described, nodes: nodes.to_vec(), points: points.to_vec(), chain: 0, lit: false, mapped_lit: None, tags: crate::routes::tags(&tag), route: None }
    }

    /// The share of the stretch of a way from its node `k` to the next.
    fn of(shares: &Shares, ways: &[Way], id: i64, k: usize) -> f64 {
        let way = ways.iter().find(|w| w.id == id).unwrap();
        shares.get(&(way.nodes[k], way.nodes[k + 1])).copied().unwrap_or(1.0)
    }

    fn ways_at(ways: &[&Way]) -> HashMap<i64, usize> {
        let mut at = HashMap::new();
        for way in ways {
            let nodes: HashSet<i64> = way.nodes.iter().copied().collect();
            for node in nodes {
                *at.entry(node).or_default() += 1;
            }
        }
        at
    }

    fn at(north: f64, east: f64) -> (f64, f64) {
        let m = road::tile::metres_per_degree(37.4);
        (37.4 + north / m[1], -122.1 + east / m[0])
    }

    /// A carriageway of four lanes splits into eight booths of one lane
    /// and joins again: the booths share the four lanes' flow, and the
    /// carriageway keeps its own.
    #[test]
    fn a_toll_plazas_lanes_share_the_flow() {
        let road = [("highway", "motorway"), ("oneway", "yes"), ("lanes", "4")];
        let booth = [("highway", "motorway"), ("oneway", "yes"), ("lanes", "1")];
        let mut ways = vec![way(1, &road, &[1, 2], &[at(0.0, 0.0), at(1000.0, 0.0)]), way(2, &road, &[3, 4], &[at(1300.0, 0.0), at(2300.0, 0.0)])];
        for k in 0..8 {
            let east = (k as f64 - 3.5) * 5.0;
            ways.push(way(10 + k, &booth, &[2, 100 + k, 3], &[at(1000.0, 0.0), at(1150.0, east), at(1300.0, 0.0)]));
        }
        let refs: Vec<&Way> = ways.iter().collect();
        let (shares, summary) = share(&refs, &ways_at(&refs));
        assert_eq!(summary.bundles, 1, "{summary:?}");
        for k in 0..8 {
            assert!((of(&shares, &ways, 10 + k, 0) - 0.5).abs() < 1e-9 && (of(&shares, &ways, 10 + k, 1) - 0.5).abs() < 1e-9, "{shares:?}");
        }
        assert_eq!(of(&shares, &ways, 1, 0), 1.0);
        assert_eq!(of(&shares, &ways, 2, 0), 1.0);
        assert_eq!(summary.over_after, 0, "{summary:?}");
        assert!(summary.over_before >= 1);
    }

    /// A collector beside an express carriageway, and an exit that comes
    /// back by a primary road: the collector and express share; the
    /// exit is not a branch.
    #[test]
    fn a_collector_shares_and_an_exit_does_not() {
        let road = [("highway", "motorway"), ("oneway", "yes"), ("lanes", "4")];
        let collector = [("highway", "motorway"), ("oneway", "yes"), ("lanes", "2")];
        let ramp = [("highway", "motorway_link"), ("oneway", "yes"), ("lanes", "1")];
        let primary = [("highway", "primary"), ("oneway", "yes"), ("lanes", "2")];
        let ways = vec![
            way(1, &road, &[1, 2], &[at(0.0, 0.0), at(1000.0, 0.0)]),
            way(2, &road, &[2, 3], &[at(1000.0, 0.0), at(2000.0, 0.0)]),
            way(3, &collector, &[2, 4, 3], &[at(1000.0, 0.0), at(1500.0, 30.0), at(2000.0, 0.0)]),
            way(4, &road, &[3, 5], &[at(2000.0, 0.0), at(3000.0, 0.0)]),
            // Off at 5 to a primary road and on again at 6.
            way(5, &road, &[5, 6], &[at(3000.0, 0.0), at(3600.0, 0.0)]),
            way(6, &ramp, &[5, 7], &[at(3000.0, 0.0), at(3100.0, 60.0)]),
            way(7, &primary, &[7, 8], &[at(3100.0, 60.0), at(3500.0, 60.0)]),
            way(8, &ramp, &[8, 6], &[at(3500.0, 60.0), at(3600.0, 0.0)]),
        ];
        let refs: Vec<&Way> = ways.iter().collect();
        let (shares, summary) = share(&refs, &ways_at(&refs));
        assert_eq!(summary.bundles, 1, "{summary:?}");
        // Four lanes' flow over six lanes.
        assert!((of(&shares, &ways, 2, 0) - 4.0 / 6.0).abs() < 1e-9 && (of(&shares, &ways, 3, 1) - 4.0 / 6.0).abs() < 1e-9, "{shares:?}");
        assert_eq!((of(&shares, &ways, 5, 0), of(&shares, &ways, 6, 0)), (1.0, 1.0), "{shares:?}");
    }

    /// A booth's way that the map leaves 30 m short of the split, as at
    /// the San Mateo-Hayward Bridge's plaza: it is joined to the split
    /// and shares the flow; the carriageway's own start is not joined.
    #[test]
    fn a_booth_short_of_its_split_is_joined_to_it() {
        let road = [("highway", "motorway"), ("oneway", "yes"), ("lanes", "4")];
        let booth = [("highway", "motorway"), ("oneway", "yes"), ("lanes", "2")];
        let ways = vec![
            way(1, &road, &[1, 2], &[at(0.0, 0.0), at(1000.0, 0.0)]),
            way(2, &booth, &[2, 10, 3], &[at(1000.0, 0.0), at(1150.0, -10.0), at(1300.0, 0.0)]),
            way(3, &booth, &[2, 11, 3], &[at(1000.0, 0.0), at(1150.0, 0.0), at(1300.0, 0.0)]),
            way(4, &booth, &[20, 12, 3], &[at(1030.0, 10.0), at(1150.0, 10.0), at(1300.0, 0.0)]),
            way(5, &road, &[3, 4], &[at(1300.0, 0.0), at(2300.0, 0.0)]),
        ];
        let refs: Vec<&Way> = ways.iter().collect();
        let (shares, summary) = share(&refs, &ways_at(&refs));
        assert_eq!((summary.loose, summary.gaps, summary.bundles), (2, 1, 1), "{summary:?}");
        // Four lanes' flow over six.
        for id in [2, 3, 4] {
            assert!((of(&shares, &ways, id, 0) - 4.0 / 6.0).abs() < 1e-9, "{shares:?}");
        }
        assert_eq!(summary.over_after, 0, "{summary:?}");
    }

    /// A booth's way that leaves the carriageway from inside one of the
    /// carriageway's ways, as at the San Mateo-Hayward Bridge's plaza:
    /// that way is a piece before the junction and a piece after, each
    /// with its share. An exit from inside the bundle keeps its volume,
    /// and the bundle's ways share what arrives among themselves.
    #[test]
    fn a_branch_from_inside_a_way_shares_with_its_pieces() {
        let road = [("highway", "motorway"), ("oneway", "yes"), ("lanes", "4")];
        let booth = [("highway", "motorway"), ("oneway", "yes"), ("lanes", "2")];
        let ramp = [("highway", "motorway_link"), ("oneway", "yes"), ("lanes", "1")];
        let primary = [("highway", "primary"), ("oneway", "yes"), ("lanes", "2")];
        let ways = vec![
            way(1, &road, &[1, 2], &[at(0.0, 0.0), at(1000.0, 0.0)]),
            way(2, &road, &[2, 10, 11, 3], &[at(1000.0, 0.0), at(1050.0, 0.0), at(1150.0, 0.0), at(1300.0, 0.0)]),
            way(3, &booth, &[2, 12, 3], &[at(1000.0, 0.0), at(1150.0, -10.0), at(1300.0, 0.0)]),
            way(4, &booth, &[10, 13, 3], &[at(1050.0, 0.0), at(1150.0, 10.0), at(1300.0, 0.0)]),
            way(5, &road, &[3, 4], &[at(1300.0, 0.0), at(2300.0, 0.0)]),
            // An exit from inside way 2, to a primary road.
            way(6, &ramp, &[11, 14], &[at(1150.0, 0.0), at(1250.0, 60.0)]),
            way(7, &primary, &[14, 15], &[at(1250.0, 60.0), at(1600.0, 60.0)]),
        ];
        let refs: Vec<&Way> = ways.iter().collect();
        let (shares, summary) = share(&refs, &ways_at(&refs));
        // Four lanes' flow over six; then what way 2 brings over six.
        let (first, second) = (4.0 / 6.0, 4.0 / 6.0 * 4.0 / 6.0);
        assert!((of(&shares, &ways, 2, 0) - first).abs() < 1e-9 && (of(&shares, &ways, 3, 0) - first).abs() < 1e-9, "{shares:?}");
        for (id, k) in [(2, 1), (2, 2), (4, 0), (4, 1)] {
            assert!((of(&shares, &ways, id, k) - second).abs() < 1e-9, "{id} {k}: {shares:?}");
        }
        assert_eq!(of(&shares, &ways, 6, 0), 1.0, "{shares:?}");
        assert_eq!(summary.over_after, 0, "{summary:?}");
    }
}
