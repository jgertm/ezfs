//! Routes: the roads with traffic (`road::traffic::carries`) followed
//! through their junctions, each with a key and a distance along it at
//! every point. A vehicle's place is a route's key and a distance
//! (`road::traffic`), so both must be the same in every tile and at
//! every level of detail.
//!
//! # How ways join into routes
//!
//! Routes are made from the whole network before its bridges are taken
//! off the ground and its tunnels left out: a route runs on across a
//! bridge and through a tunnel, and its distances count their length.
//!
//! At each node where ways end, the ends are paired as a driver would
//! go on: an end where traffic arrives with one where it leaves (any
//! end of a way that runs both ways). Of the pairs whose turn is under
//! `MOST_TURN`, the straightest is taken first, with a penalty for a
//! change of class (`CLASS_TURN`) or of reference or name
//! (`NAME_TURN`). A ramp or a link joins only its own class. This is
//! the method of "strokes" in cartographic generalisation: Thomson and
//! Richardson, "The 'good continuation' principle of perceptual
//! organization applied to the generalization of road networks", ICA
//! 1999. The angles and penalties are chosen.
//!
//! # Key and distance
//!
//! A route's key is its lowest way id, its two halves folded into 32
//! bits as `network::chain` folds them. Its distance runs from the end
//! where it begins, along the full geometry of its ways, in the
//! direction of traffic for a one-way route. A ring begins at its
//! lowest way.
//!
//! Its class of speed is the mean of its ways' limits, weighted by
//! length: the tagged `maxspeed`, else the class's default
//! (`traffic::default_speed`). Its volume a lane is that of its ways'
//! classes and built-up land, weighted by length (`traffic::volume`).

use std::collections::HashMap;

use road::Jurisdiction;
use road::class::Class;
use road::traffic;

use crate::osm::{Way, length};

/// The most a route turns at a junction, degrees.
const MOST_TURN: f64 = 50.0;
/// What a change of class or of reference adds to a turn, degrees.
const CLASS_TURN: f64 = 25.0;
const NAME_TURN: f64 = 20.0;

/// What a way of a route needs from the map besides its description.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Tags {
    /// A hash of its `ref`, else its `name`; 0 for neither.
    pub name: u32,
    /// Its tagged speed limit, m/s.
    pub maxspeed: Option<f32>,
    /// Whether it runs through built-up land (`land::Land::built`).
    pub urban: bool,
}

/// A way's place on its route.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct OnRoute {
    pub key: u32,
    pub speed: u8,
    pub volume: u8,
    /// The distance along the route at each point of the way, m.
    pub along: Vec<f64>,
}

/// The tags a route reads, from a way's tags.
pub fn tags<'t>(tag: &dyn Fn(&str) -> Option<&'t str>) -> Tags {
    let name = tag("ref").or_else(|| tag("name")).map_or(0, |text| {
        // FNV-1a, 32 bits: only for telling names apart.
        text.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193)).max(1)
    });
    Tags { name, maxspeed: tag("maxspeed").and_then(maxspeed), urban: false }
}

/// A `maxspeed` value, m/s: "65 mph", "100", "50 km/h". None for
/// "none", "signals", a country's code and the like.
pub fn maxspeed(text: &str) -> Option<f32> {
    let text = text.split(';').next()?.trim();
    let at = text.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(text.len());
    let value: f32 = text[..at].parse().ok()?;
    let unit = text[at..].trim();
    let per_hour = match unit {
        "" | "km/h" | "kmh" | "kph" => 1000.0,
        "mph" => 1609.344,
        "knots" => 1852.0,
        _ => return None,
    };
    let metres_per_second = value * per_hour / 3600.0;
    (1.0..100.0).contains(&metres_per_second).then_some(metres_per_second)
}

/// Each route's ways: by way id, its place on its route.
pub type Routes = HashMap<i64, OnRoute>;

/// Joins the ways with traffic into routes. `ways` are every way that
/// may be one: on the ground, the bridges as on the ground, and the
/// tunnels.
pub fn build(ways: &[&Way], jurisdiction: Jurisdiction) -> Routes {
    let ways: Vec<&Way> = ways.iter().copied().filter(|w| traffic::carries(w.described.class) && w.points.len() >= 2).collect();
    // Each way's two ends: 0 its first node, 1 its last.
    let mut ends: HashMap<i64, Vec<(usize, usize)>> = HashMap::new();
    for (n, way) in ways.iter().enumerate() {
        ends.entry(way.nodes[0]).or_default().push((n, 0));
        ends.entry(*way.nodes.last().expect("a way has nodes")).or_default().push((n, 1));
    }
    // The bearing of a way at an end, pointing away from the node, in
    // a plane about it.
    let bearing = |way: &Way, end: usize| {
        let (a, b) = if end == 0 { (way.points[0], way.points[1]) } else { (way.points[way.points.len() - 1], way.points[way.points.len() - 2]) };
        let m = road::tile::metres_per_degree(a.0);
        ((b.1 - a.1) * m[0]).atan2((b.0 - a.0) * m[1])
    };
    // Candidate pairs at each node, in the order of the nodes' ids.
    let mut nodes: Vec<i64> = ends.keys().copied().collect();
    nodes.sort_unstable();
    let mut next: Vec<[Option<(usize, usize)>; 2]> = vec![[None; 2]; ways.len()];
    for node in nodes {
        let here = &ends[&node];
        let mut pairs = Vec::new();
        for (i, &(a, ea)) in here.iter().enumerate() {
            for &(b, eb) in &here[i + 1..] {
                if a == b {
                    continue;
                }
                let (wa, wb) = (ways[a], ways[b]);
                // Traffic must be able to come in on one and leave on
                // the other: a one-way arrives at its last node and
                // leaves from its first.
                let flows = |w: &Way, e: usize, arrive: bool| !w.described.one_way || (e == 1) == arrive;
                if !((flows(wa, ea, true) && flows(wb, eb, false)) || (flows(wb, eb, true) && flows(wa, ea, false))) {
                    continue;
                }
                let (ca, cb) = (wa.described.class, wb.described.class);
                let slip = |c: Class| matches!(c, Class::Ramp | Class::Link);
                if (slip(ca) || slip(cb)) && ca != cb {
                    continue;
                }
                // Going straight on, the two bearings away from the node
                // are opposite.
                let turn = (180.0 - (bearing(wa, ea) - bearing(wb, eb)).to_degrees().rem_euclid(360.0)).abs();
                let named = wa.tags.name != 0 && wb.tags.name != 0 && wa.tags.name != wb.tags.name;
                let score = turn + if ca != cb { CLASS_TURN } else { 0.0 } + if named { NAME_TURN } else { 0.0 };
                if turn <= MOST_TURN {
                    pairs.push((score, a, ea, b, eb));
                }
            }
        }
        pairs.sort_by(|x, y| x.0.total_cmp(&y.0).then((x.1, x.2, x.3, x.4).cmp(&(y.1, y.2, y.3, y.4))));
        for (_, a, ea, b, eb) in pairs {
            if next[a][ea].is_none() && next[b][eb].is_none() {
                next[a][ea] = Some((b, eb));
                next[b][eb] = Some((a, ea));
            }
        }
    }
    // Walk each route from a free end; then the rings.
    let mut taken = vec![false; ways.len()];
    let mut routes = Routes::new();
    let mut order: Vec<usize> = (0..ways.len()).collect();
    order.sort_by_key(|&n| ways[n].id);
    let free: Vec<(usize, usize)> = order.iter().flat_map(|&n| [(n, 0), (n, 1)]).filter(|&(n, e)| next[n][e].is_none()).collect();
    let starts = free.into_iter().chain(order.iter().map(|&n| (n, 0)));
    for (first, end) in starts {
        if taken[first] {
            continue;
        }
        // The ways in order, each entered at `end`.
        let mut run = Vec::new();
        let (mut way, mut entered) = (first, end);
        loop {
            taken[way] = true;
            run.push((way, entered));
            match next[way][1 - entered] {
                Some((n, e)) if !taken[n] => (way, entered) = (n, e),
                _ => break,
            }
        }
        // Against a one-way: the route runs the other way.
        if run.iter().any(|&(n, e)| ways[n].described.one_way && e == 1) {
            run.reverse();
            for step in &mut run {
                step.1 = 1 - step.1;
            }
        }
        let key = {
            let id = run.iter().map(|&(n, _)| ways[n].id).min().expect("a route has a way") as u64;
            (id ^ id >> 32) as u32
        };
        let (mut weight, mut speed, mut volume) = (0.0, 0.0, 0.0);
        let mut along = 0.0;
        let mut placed = Vec::with_capacity(run.len());
        for &(n, entered) in &run {
            let way = ways[n];
            let mut points = way.points.clone();
            if entered == 1 {
                points.reverse();
            }
            let mut at = vec![along];
            for pair in points.windows(2) {
                along += length(pair);
                at.push(along);
            }
            if entered == 1 {
                at.reverse();
            }
            let metres = length(&way.points);
            weight += metres;
            speed += metres * way.tags.maxspeed.map_or_else(|| traffic::default_speed(way.described.class, jurisdiction), |v| v as f64);
            volume += metres * traffic::volume(way.described.class, way.tags.urban).unwrap_or(0.0);
            placed.push((way.id, at));
        }
        let weight = weight.max(1e-9);
        let speed = traffic::speed_class(speed / weight) as u8;
        let volume = traffic::volume_byte(volume / weight);
        for (id, along) in placed {
            routes.insert(id, OnRoute { key, speed, volume, along });
        }
    }
    routes
}

/// Gives each way of the network its place on its route, from its
/// nodes: after the bridges are taken off the ground and the ways are
/// chained, a way may be a piece of one that was mapped, or several run
/// together. A node a cut made has the distance of where it is between
/// the nodes either side. A way that crosses from one route to another
/// is cut there into a way for each.
/// Where a split's branches share one flow (`flow::share`), each
/// stretch's share lowers its volume, and a way is cut where its
/// volume changes.
pub fn assign(ways: &mut Vec<Way>, routes: &Routes, mapped: &[&Way], shares: &crate::flow::Shares) {
    // Each node of a way with a route: its route and distance.
    let mut at: HashMap<i64, Vec<(i64, u32, f64)>> = HashMap::new();
    for way in mapped {
        if let Some(route) = routes.get(&way.id) {
            for (&node, &s) in way.nodes.iter().zip(&route.along) {
                at.entry(node).or_default().push((way.id, route.key, s));
            }
        }
    }
    let by_key: HashMap<u32, (u8, u8)> = routes.values().map(|r| (r.key, (r.speed, r.volume))).collect();
    let mut out = Vec::with_capacity(ways.len());
    for way in ways.drain(..) {
        if !traffic::carries(way.described.class) || way.nodes.len() != way.points.len() {
            out.push(way);
            continue;
        }
        // Each point's candidates; a point no route has, none.
        let candidates: Vec<&[(i64, u32, f64)]> = way.nodes.iter().map(|n| at.get(n).map_or(&[][..], Vec::as_slice)).collect();
        let mut keys: Vec<Option<u32>> = candidates.iter().map(|c| (c.len() == 1).then(|| c[0].1)).collect();
        // A junction's point takes the route of a point beside it that
        // it has; failing that, of the way's own id.
        for pass in 0..2 {
            for i in 0..keys.len() {
                if keys[i].is_some() || candidates[i].is_empty() {
                    continue;
                }
                let near = [i.checked_sub(1), (i + 1 < keys.len()).then_some(i + 1)];
                let beside = near.iter().flatten().filter_map(|&j| keys[j]).find(|k| candidates[i].iter().any(|c| c.1 == *k));
                keys[i] = beside.or_else(|| (pass == 1).then(|| candidates[i].iter().find(|c| c.0 == way.id).unwrap_or(&candidates[i][0]).1));
            }
        }
        // Runs of one route; a cut's point (no candidates) joins the run
        // it is in.
        let mut runs: Vec<(u32, Vec<usize>)> = Vec::new();
        for i in 0..keys.len() {
            match (keys[i], runs.last_mut()) {
                (None, Some(run)) => run.1.push(i),
                (None, None) => runs.push((0, vec![i])),
                (Some(k), Some(run)) if run.0 == k || run.0 == 0 => {
                    run.0 = k;
                    run.1.push(i);
                }
                // The point where the routes meet ends one and begins
                // the other.
                (Some(k), Some(_)) => runs.push((k, vec![i - 1, i])),
                (Some(k), None) => runs.push((k, vec![i])),
            }
        }
        for (key, indices) in runs {
            let nodes: Vec<i64> = indices.iter().map(|&i| way.nodes[i]).collect();
            let points: Vec<(f64, f64)> = indices.iter().map(|&i| way.points[i]).collect();
            if points.len() < 2 {
                continue;
            }
            let known: Vec<Option<f64>> = indices.iter().map(|&i| candidates[i].iter().find(|c| c.1 == key).map(|c| c.2)).collect();
            let Some(along) = (key != 0).then(|| fill(&points, &known)).flatten() else {
                out.push(Way { nodes, points, route: None, ..way.clone() });
                continue;
            };
            // One speed along the whole route, so that its vehicles keep
            // their places; the volume of the way's own class and land,
            // where vehicles may come and go, at its pieces' shares where
            // the flow is shared (`flow`): a way for each volume.
            let (speed, mean) = by_key[&key];
            // Each stretch's share; a stretch to a cut's node (no node of
            // the map) has its neighbour's.
            let mut stretch: Vec<Option<f64>> = nodes
                .windows(2)
                .map(|pair| (pair[0] >= 0 && pair[1] >= 0).then(|| shares.get(&(pair[0], pair[1])).copied().unwrap_or(1.0)))
                .collect();
            for j in 1..stretch.len() {
                stretch[j] = stretch[j].or(stretch[j - 1]);
            }
            for j in (0..stretch.len().saturating_sub(1)).rev() {
                stretch[j] = stretch[j].or(stretch[j + 1]);
            }
            let volume = |j: usize| {
                let share = stretch[j].unwrap_or(1.0);
                traffic::volume(way.described.class, way.tags.urban).map_or(mean, |v| traffic::volume_byte(v * share))
            };
            let mut from = 0;
            for j in 1..indices.len() {
                if j + 1 < indices.len() && volume(j) == volume(from) {
                    continue;
                }
                let route = OnRoute { key, speed, volume: volume(from), along: along[from..=j].to_vec() };
                out.push(Way { nodes: nodes[from..=j].to_vec(), points: points[from..=j].to_vec(), route: Some(route), ..way.clone() });
                from = j;
            }
        }
    }
    out.sort_by_key(|way| way.id);
    *ways = out;
}

/// Distances at every point from those known at some: between two
/// known, by the distance along the line; beyond the last known, on at
/// the rate of the two nearest. None if fewer than two are known.
fn fill(points: &[(f64, f64)], known: &[Option<f64>]) -> Option<Vec<f64>> {
    let mut walked = vec![0.0];
    for pair in points.windows(2) {
        walked.push(walked[walked.len() - 1] + length(pair));
    }
    let given: Vec<usize> = (0..points.len()).filter(|&i| known[i].is_some()).collect();
    if given.len() < 2 {
        return None;
    }
    let value = |i: usize| known[i].expect("a known distance");
    Some(
        (0..points.len())
            .map(|i| {
                if let Some(s) = known[i] {
                    return s;
                }
                let after = given.iter().position(|&g| g > i);
                let (a, b) = match after {
                    Some(0) => (given[0], given[1]),
                    Some(n) => (given[n - 1], given[n]),
                    None => (given[given.len() - 2], given[given.len() - 1]),
                };
                let rate = (value(b) - value(a)) / (walked[b] - walked[a]).max(1e-9);
                value(a) + rate * (walked[i] - walked[a])
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use road::rules::describe;

    fn way(id: i64, tags: &[(&'static str, &'static str)], nodes: &[i64], points: &[(f64, f64)]) -> Way {
        let tag = |key: &str| tags.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
        let described = describe(&tag, Jurisdiction::UsCa).unwrap().unwrap();
        Way {
            id,
            described,
            nodes: nodes.to_vec(),
            points: points.to_vec(),
            chain: 0,
            lit: false,
            mapped_lit: None,
            tags: super::tags(&tag),
            route: None,
        }
    }

    /// A metre north and east of a place, in degrees.
    fn at(north: f64, east: f64) -> (f64, f64) {
        let m = road::tile::metres_per_degree(37.4);
        (37.4 + north / m[1], -122.1 + east / m[0])
    }

    #[test]
    fn a_carriageway_runs_on_through_its_ramps() {
        let motorway = [("highway", "motorway")];
        let ways = [
            way(30, &motorway, &[1, 2], &[at(0.0, 0.0), at(1000.0, 0.0)]),
            // On past an exit: a ramp leaves at node 2, the carriageway
            // runs on, a little to the side.
            way(20, &motorway, &[2, 3], &[at(1000.0, 0.0), at(2000.0, 30.0)]),
            way(40, &[("highway", "motorway_link")], &[2, 4], &[at(1000.0, 0.0), at(1300.0, 150.0)]),
            // A tunnel's way, then on.
            way(50, &motorway, &[3, 5], &[at(2000.0, 30.0), at(2500.0, 30.0)]),
        ];
        let refs: Vec<&Way> = ways.iter().collect();
        let routes = build(&refs, Jurisdiction::UsCa);
        let main = &routes[&30];
        assert_eq!(routes[&20].key, main.key);
        assert_eq!(routes[&50].key, main.key);
        // The lowest way's id is the key.
        assert_eq!(main.key, 20);
        assert_ne!(routes[&40].key, main.key);
        // Distances run on, in the direction of traffic.
        assert_eq!(main.along[0], 0.0);
        assert!((main.along[1] - 1000.0).abs() < 1.0);
        assert!((routes[&20].along[0] - main.along[1]).abs() < 1e-9);
        assert!((routes[&50].along[1] - 2500.4).abs() < 1.0, "{:?}", routes[&50].along);
        // 65 mph is class 21, 29.1 m/s against 29.0.
        assert_eq!(main.speed, traffic::speed_class(65.0 * 0.44704) as u8);
    }

    #[test]
    fn a_piece_of_a_way_keeps_its_distances_and_a_cut_has_its_own() {
        let motorway = [("highway", "motorway")];
        let mapped = [way(7, &motorway, &[1, 2, 3], &[at(0.0, 0.0), at(100.0, 0.0), at(300.0, 0.0)])];
        let refs: Vec<&Way> = mapped.iter().collect();
        let routes = build(&refs, Jurisdiction::UsCa);
        // A piece from a cut 150 m along to the end.
        let mut ways = vec![Way { nodes: vec![-3, 3], points: vec![at(150.0, 0.0), at(300.0, 0.0)], ..mapped[0].clone() }];
        // One point known: no distances.
        assign(&mut ways, &routes, &refs, &Default::default());
        assert_eq!(ways[0].route, None);
        let mut ways = vec![Way { nodes: vec![-2, 2, 3], points: vec![at(50.0, 0.0), at(100.0, 0.0), at(300.0, 0.0)], ..mapped[0].clone() }];
        assign(&mut ways, &routes, &refs, &Default::default());
        let along = &ways[0].route.as_ref().unwrap().along;
        assert!((along[0] - 50.0).abs() < 0.01 && (along[2] - 300.0).abs() < 0.5, "{along:?}");
    }

    #[test]
    fn speed_limits_are_read() {
        assert!((maxspeed("65 mph").unwrap() - 29.06).abs() < 0.01);
        assert!((maxspeed("100").unwrap() - 27.78).abs() < 0.01);
        assert_eq!(maxspeed("none"), None);
        assert_eq!(maxspeed("signals"), None);
    }
}
