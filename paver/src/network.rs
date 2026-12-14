//! The network as a whole: which ways run on into each other, where a
//! landmark takes a road over, and each level's tiles.

use std::collections::{BTreeSet, HashMap};

use landmark::bridge::Bridge;
use road::grid::REACH;
use road::tile::{Line, UNITS, lattice, metres_per_degree, spacing, step, tolerance};
use road::simplify;
use terrain::TileId;

use crate::osm::Way;

/// Where tiles are cut: at the root level under the roots, below it
/// under the blocks.
pub struct Region<'a> {
    pub root_level: u8,
    pub roots: &'a BTreeSet<TileId>,
    pub block_level: u8,
    pub blocks: &'a BTreeSet<TileId>,
}

impl Region<'_> {
    /// Whether a tile is one the set may hold.
    pub fn has(&self, id: TileId) -> bool {
        if id.level < self.block_level {
            id.level >= self.root_level && self.roots.contains(&id.ancestor(self.root_level))
        } else {
            self.blocks.contains(&id.ancestor(self.block_level))
        }
    }

    pub fn in_blocks(&self, (lat, lon): (f64, f64)) -> bool {
        self.blocks.contains(&TileId::containing(self.block_level, lat, lon))
    }

    /// Whether a way of a class first held at `min_level` could be in
    /// any tile: judged by a box about it, a tile wider all round.
    pub fn holds(&self, points: &[(f64, f64)], min_level: u8) -> bool {
        let bounds = |f: fn(f64, f64) -> f64, start: f64, pick: fn(&(f64, f64)) -> f64| points.iter().map(pick).fold(start, f);
        let (south, north) = (bounds(f64::min, 90.0, |p| p.0), bounds(f64::max, -90.0, |p| p.0));
        let (west, east) = (bounds(f64::min, 180.0, |p| p.1), bounds(f64::max, -180.0, |p| p.1));
        let near = |tiles: &BTreeSet<TileId>| {
            tiles.iter().any(|tile| {
                let size = tile.size();
                south <= tile.south() + 2.0 * size && north >= tile.south() - size && west <= tile.west() + 2.0 * size && east >= tile.west() - size
            })
        };
        near(self.blocks) || (min_level < self.block_level && near(self.roots))
    }
}

/// Joins ways that run on into each other, and gives those that do
/// one chain number.
///
/// Two ways run on into each other where both end on a node that no
/// third way touches, and they are of the same class. A road mapped in
/// pieces (at every change of lanes, name or speed limit) is then one
/// road to the shader, whose paint runs through; where another road
/// joins or crosses, the chains differ and the paint stops.
///
/// Of a chain's ways, those that are drawn alike (the same width,
/// lanes, surface and paint) and follow one another become one way: a
/// way's description is then stored once, a level of detail can leave
/// out the node between them, and a broken line's stripes run through.
/// A way that runs both ways is turned round where that makes it
/// follow; a one-way is not.
pub fn chain(ways: &mut Vec<Way>) {
    // Only two distinct endpoints with no other incident segment can
    // form a joint. Cap the count at three and store endpoints inline.
    #[derive(Default)]
    struct Touch {
        count: u8,
        ends: [Option<usize>; 2],
    }
    let mut touching: laps::ids::IdMap<Touch> = Default::default();
    for (index, way) in ways.iter().enumerate() {
        let last = way.nodes.len() - 1;
        for (n, &node) in way.nodes.iter().enumerate() {
            let t = touching.entry(node).or_default();
            if t.count < 2 && (n == 0 || n == last) {
                t.ends[t.count as usize] = Some(index);
            }
            t.count = (t.count + 1).min(3);
        }
    }
    let mut parent: Vec<usize> = (0..ways.len()).collect();
    fn find(parent: &mut [usize], mut n: usize) -> usize {
        while parent[n] != n {
            parent[n] = parent[parent[n]];
            n = parent[n];
        }
        n
    }
    // The way that follows each way at its end, and the one before it
    // at its beginning, where they can become one.
    let mut after: Vec<Option<usize>> = vec![None; ways.len()];
    let mut before: Vec<Option<usize>> = vec![None; ways.len()];
    let mut joints: Vec<(i64, usize, usize)> = touching
        .iter()
        .filter_map(|(&node, t)| match (t.count, t.ends) {
            (2, [Some(a), Some(b)]) if a != b && ways[a].described.class == ways[b].described.class => Some((node, a.min(b), a.max(b))),
            _ => None,
        })
        .collect();
    // In the order of the nodes' ids, so that the result does not
    // depend on the order a hash map gave them in.
    joints.sort_unstable();
    for &(node, a, b) in &joints {
        let (root_a, root_b) = (find(&mut parent, a), find(&mut parent, b));
        parent[root_a.max(root_b)] = root_a.min(root_b);
        if ways[a].described != ways[b].described || ways[a].lit != ways[b].lit {
            continue;
        }
        let ends_on = |way: &Way| *way.nodes.last().expect("a way has nodes") == node;
        let begins_on = |way: &Way| way.nodes[0] == node;
        // Head to head or tail to tail: one that is joined to nothing
        // yet is turned round, if its traffic runs both ways.
        if !ways[a].described.one_way && ends_on(&ways[a]) == ends_on(&ways[b]) && begins_on(&ways[a]) == begins_on(&ways[b]) {
            let free = [b, a].into_iter().find(|&n| after[n].is_none() && before[n].is_none());
            if let Some(n) = free {
                ways[n].nodes.reverse();
                ways[n].points.reverse();
            }
        }
        let (first, second) = match (ends_on(&ways[a]) && after[a].is_none(), begins_on(&ways[b]) && before[b].is_none()) {
            (true, true) => (a, b),
            _ if ends_on(&ways[b]) && after[b].is_none() && begins_on(&ways[a]) && before[a].is_none() => (b, a),
            _ => continue,
        };
        after[first] = Some(second);
        before[second] = Some(first);
    }
    for index in 0..ways.len() {
        let id = ways[find(&mut parent, index)].id as u64;
        // The low bits of a way's id are as good as a hash; folded so
        // that ids 2^32 apart differ.
        ways[index].chain = (id ^ id >> 32) as u32;
    }
    // Each run of ways from the one nothing precedes; a ring of ways
    // has no such way and is begun at its lowest.
    let mut taken = vec![false; ways.len()];
    let mut joined = Vec::with_capacity(ways.len());
    let starts = (0..ways.len()).filter(|&n| before[n].is_none()).chain(0..ways.len()).collect::<Vec<_>>();
    for start in starts {
        if taken[start] {
            continue;
        }
        let mut way = ways[start].clone();
        taken[start] = true;
        let mut next = after[start];
        while let Some(n) = next.filter(|&n| !taken[n]) {
            taken[n] = true;
            way.nodes.extend(&ways[n].nodes[1..]);
            way.points.extend(&ways[n].points[1..]);
            next = after[n];
        }
        joined.push(way);
    }
    joined.sort_by_key(|way| way.id);
    *ways = joined;
}

/// Takes a landmark bridge's roads over from the network: no way is
/// left on its deck, and the ways mapped as the bridge are drawn on
/// the ground from where its deck ends, so that the road meets the
/// deck at both abutments. `spans` are the file's bridges as they
/// would lie on the ground. Returns how many pieces of them were
/// taken up.
///
/// The deck begins and ends where the survey found it (`Bridge`'s
/// stations 0 and `length`), which is not where the map's bridge ways
/// do: the map's are a few metres off, and its bridge may take in a
/// stretch of causeway.
pub fn join(ways: &mut Vec<Way>, bridge: &Bridge, spans: &[Way]) -> usize {
    // Wider than any deck, and as far beyond the ends as the
    // description's sections run.
    const REACH_ACROSS: f64 = 60.0;
    let locate = |(lat, lon): (f64, f64)| {
        bridge.locate(geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, 0.0)), REACH_ACROSS)
    };
    let edges = |station: f64| {
        let nearest = bridge.deck().min_by(|a, b| (a.station - station).abs().total_cmp(&(b.station - station).abs()));
        nearest.and_then(|section| section.edges).unwrap_or([-REACH_ACROSS, REACH_ACROSS])
    };
    // Whether a point is on the deck.
    let on_deck = |point: (f64, f64)| {
        locate(point).is_some_and(|(station, offset, _)| {
            let [left, right] = edges(station);
            (0.0..=bridge.length).contains(&station) && offset >= left - 1.0 && offset <= right + 1.0
        })
    };
    let off_deck = |way: &Way| off(way, &on_deck);

    // A box about the bridge and two hundred metres more, so that
    // only the ways around it are looked at closely.
    let corners: Vec<(f64, f64)> = bridge
        .sections
        .iter()
        .map(|section| {
            let g = geodesy::from_ecef(section.position());
            (g.lat.to_degrees(), g.lon.to_degrees())
        })
        .collect();
    let bound = |pick: fn(&(f64, f64)) -> f64, fold: fn(f64, f64) -> f64, start: f64| corners.iter().map(pick).fold(start, fold);
    let pad = 0.002;
    let (south, north) = (bound(|p| p.0, f64::min, 90.0) - pad, bound(|p| p.0, f64::max, -90.0) + pad);
    let (west, east) = (bound(|p| p.1, f64::min, 180.0) - pad, bound(|p| p.1, f64::max, -180.0) + pad);
    let near = |way: &Way| way.points.iter().any(|&(lat, lon)| lat >= south && lat <= north && lon >= west && lon <= east);
    let mut kept = Vec::with_capacity(ways.len());
    for way in ways.drain(..) {
        if !near(&way) || !way.points.iter().any(|&p| on_deck(p)) {
            kept.push(way);
            continue;
        }
        for (nodes, points) in off_deck(&way) {
            kept.push(Way { nodes, points, ..way.clone() });
        }
    }
    let mut taken = 0;
    for span in spans.iter().filter(|span| bridge.sources.osm.ways.contains(&span.id)) {
        for (nodes, points) in off_deck(span) {
            kept.push(Way { nodes, points, ..span.clone() });
            taken += 1;
        }
    }
    kept.sort_by_key(|way| way.id);
    *ways = kept;
    taken
}

/// The pieces of a way off a deck, `on` saying which points are on it,
/// cut where the way crosses its edge: found by halving, since a deck's
/// stations are not linear in latitude and longitude. A cut is a node
/// no other way has, numbered as the negative of the next.
fn off(way: &Way, on: &dyn Fn((f64, f64)) -> bool) -> Vec<(Vec<i64>, Vec<(f64, f64)>)> {
    let mut pieces: Vec<(Vec<i64>, Vec<(f64, f64)>)> = Vec::new();
    let mut open: Option<(Vec<i64>, Vec<(f64, f64)>)> = None;
    let crossing = |mut off: (f64, f64), mut inside: (f64, f64)| {
        for _ in 0..40 {
            let middle = ((off.0 + inside.0) / 2.0, (off.1 + inside.1) / 2.0);
            if on(middle) { inside = middle } else { off = middle }
        }
        off
    };
    for (n, (&node, &point)) in way.nodes.iter().zip(&way.points).enumerate() {
        let here = on(point);
        let before = n.checked_sub(1).map(|m| (way.points[m], on(way.points[m])));
        match (here, &mut open) {
            (false, Some(piece)) => {
                piece.0.push(node);
                piece.1.push(point);
            }
            (false, None) => {
                let mut piece = (Vec::new(), Vec::new());
                if let Some((last, true)) = before {
                    piece.0.push(-node);
                    piece.1.push(crossing(point, last));
                }
                piece.0.push(node);
                piece.1.push(point);
                open = Some(piece);
            }
            (true, Some(piece)) => {
                let (last, _) = before.expect("a piece is open after a point");
                piece.0.push(-node);
                piece.1.push(crossing(last, point));
                pieces.extend(open.take());
            }
            (true, None) => {}
        }
    }
    pieces.extend(open);
    // A sliver where the deck's end and the way's last node are a
    // rounding apart is no piece.
    pieces.retain(|piece| piece.1.len() >= 2 && crate::osm::length(&piece.1) >= 0.5);
    pieces
}

/// The map's bridges made into decks of their own (`landmark::viaduct`):
/// each way a deck carries, on the bridge or on the road it is carried
/// on over, is drawn on the ground only off the deck; a bridge way of
/// no deck made is drawn on the ground whole. Ways that pass under a
/// deck are not its, and are left as they are. Returns how many pieces
/// of bridge ways were taken up.
pub fn carry(ways: &mut Vec<Way>, spans: &[Way], decks: &landmark::span::Spans, made: &[landmark::viaduct::Summary], landmarks: &[i64]) -> usize {
    use std::collections::HashMap;
    let index: HashMap<i64, usize> = decks.spans.iter().enumerate().map(|(n, s)| (s.id, n)).collect();
    let mut footprints: HashMap<i64, Vec<landmark::viaduct::Footprint>> = HashMap::new();
    for summary in made {
        let Some(&n) = index.get(&summary.id) else { continue };
        let span = &decks.spans[n];
        for id in span.ways.iter().map(|w| w.id).chain(span.approaches.iter().flatten().copied()) {
            footprints.entry(id).or_default().push(landmark::viaduct::Footprint::new(span, summary));
        }
    }
    let surfaces = road_surfaces(decks, made);
    // A margin beyond the deck's edges: the road drawn on the ground
    // has the width of its own class, which may be more.
    const MARGIN: f64 = 1.0;
    let mut kept = Vec::with_capacity(ways.len());
    for way in ways.drain(..) {
        match footprints.get(&way.id) {
            Some(feet) => {
                let on = |(lat, lon): (f64, f64)| feet.iter().any(|f| f.contains(lat, lon, MARGIN));
                for (nodes, points) in off(&way, &on) {
                    kept.push(Way { nodes, points, ..way.clone() });
                }
            }
            None => kept.push(way),
        }
    }
    let mut taken = 0;
    for span in spans.iter().filter(|s| !landmarks.contains(&s.id)) {
        match footprints.get(&span.id) {
            Some(feet) => {
                let on = |(lat, lon): (f64, f64)| feet.iter().any(|f| f.contains(lat, lon, MARGIN));
                let mut described = span.described.clone();
                if let Some(&surface) = surfaces.get(&span.id) {
                    described.surface = surface;
                }
                for (nodes, points) in off(span, &on) {
                    kept.push(Way { nodes, points, described: described.clone(), ..span.clone() });
                    taken += 1;
                }
            }
            None => {
                kept.push(span.clone());
                taken += 1;
            }
        }
    }
    kept.sort_by_key(|way| way.id);
    *ways = kept;
    taken
}

/// The surface of the road each deck's bridge ways carry on from, by
/// way: what its ground pieces beyond the deck are drawn with, as the
/// deck's roadway is (`landmark::viaduct::concrete_road`): the map's tag
/// at the ends, concrete only where every tagged end is; where neither
/// end is tagged, the deck's own.
fn road_surfaces(decks: &landmark::span::Spans, made: &[landmark::viaduct::Summary]) -> std::collections::HashMap<i64, road::Surface> {
    use std::collections::HashMap;
    let index: HashMap<i64, usize> = decks.spans.iter().enumerate().map(|(n, s)| (s.id, n)).collect();
    let mut out = HashMap::new();
    for summary in made {
        let Some(&n) = index.get(&summary.id) else { continue };
        let span = &decks.spans[n];
        // The map's surface tag at each end, where there is one; where
        // neither end has one, the deck's own tag stands.
        let either: Vec<road::Surface> = span.surfaces.iter().flatten().filter_map(|s| road::Surface::tagged(s)).collect();
        let Some(&first) = either.iter().find(|&&s| s != road::Surface::Concrete).or(either.first()) else { continue };
        for way in &span.ways {
            out.insert(way.id, first);
        }
    }
    out
}

/// Whether a segment comes within a box grown by a margin: the box
/// from `low` to `high`, all in one plane.
fn touches(a: [f64; 2], b: [f64; 2], low: [f64; 2], high: [f64; 2]) -> bool {
    // Liang and Barsky's clipping of a segment to a box: "A New Concept
    // and Method for Line Clipping", ACM Transactions on Graphics 3(1),
    // 1984.
    let (mut enter, mut leave) = (0.0f64, 1.0f64);
    for axis in 0..2 {
        let d = b[axis] - a[axis];
        if d == 0.0 {
            if a[axis] < low[axis] || a[axis] > high[axis] {
                return false;
            }
            continue;
        }
        let (t0, t1) = ((low[axis] - a[axis]) / d, (high[axis] - a[axis]) / d);
        enter = enter.max(t0.min(t1));
        leave = leave.min(t0.max(t1));
    }
    enter <= leave
}

/// The tiles of a level and their lines: every way of the classes the
/// level holds, simplified, in each tile it comes within reach of.
#[cfg(test)]
pub fn cut(ways: &[Way], level: u8, region: &Region) -> HashMap<TileId, Vec<Line>> {
    cut_in(ways,level,region,None)
}
pub fn cut_in(ways: &[Way], level: u8, region: &Region, block: Option<TileId>) -> HashMap<TileId, Vec<Line>> {
    let mut tiles: HashMap<TileId, Vec<Line>> = HashMap::new();
    let units = UNITS as i64;
    let step = step(level);
    for way in ways.iter().filter(|way| way.described.min_level <= level) {
        let d = &way.described;
        // Simplified in the plane tangent at the way's beginning,
        // which over a way's length is as good as the ellipsoid.
        let scale = metres_per_degree(way.points[0].0);
        let plane: Vec<[f64; 2]> = way.points.iter().map(|&(lat, lon)| [lon * scale[0], lat * scale[1]]).collect();
        let kept = simplify::keep(&plane, tolerance(level));
        let mut points: Vec<[i64; 2]> = kept.iter().map(|&n| lattice(level, way.points[n].0, way.points[n].1)).collect();
        // The route's distance at each kept point, the first of points
        // that fall on one place of the lattice.
        let mut on_route: Vec<i64> = match &way.route {
            Some(route) => kept.iter().map(|&n| road::tile::route_units(level, route.along[n])).collect(),
            None => Vec::new(),
        };
        if way.route.is_some() {
            let mut n = 1;
            while n < points.len() {
                if points[n] == points[n - 1] {
                    points.remove(n);
                    on_route.remove(n);
                } else {
                    n += 1;
                }
            }
        }
        points.dedup();
        if points.len() < 2 {
            continue;
        }
        // Distance along the way at each point, on the lattice's own
        // points so that every tile agrees.
        let place = |p: [i64; 2]| (p[1] as f64 * step - 90.0, p[0] as f64 * step - 180.0);
        let mut along = vec![0.0f64];
        for pair in points.windows(2) {
            along.push(along[along.len() - 1] + crate::osm::length(&[place(pair[0]), place(pair[1])]));
        }
        // How near a tile a segment must come to be in it: half the
        // road's width and the shader's reach, in lattice steps.
        let per_step = metres_per_degree(way.points[0].0).map(|m| m * step);
        let reach = d.width / 2.0 + (REACH as f64 + 0.5) * spacing(level);
        let margin = [reach / per_step[0] * 1.05, reach / per_step[1]];
        // The line being made in each tile, and the segment it ends on.
        let mut open: HashMap<TileId, (usize, usize)> = HashMap::new();
        for (n, pair) in points.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            let span = |axis: usize| {
                let (low, high) = (a[axis].min(b[axis]) as f64 - margin[axis], a[axis].max(b[axis]) as f64 + margin[axis]);
                (low / units as f64).floor() as i64..=(high / units as f64).floor() as i64
            };
            for y in span(1) {
                for x in span(0) {
                    if x < 0 || y < 0 || x >= (2i64 << level) || y >= (1i64 << level) {
                        continue;
                    }
                    let id = TileId { level, x: x as u32, y: y as u32 };
                    if !region.has(id) || block.is_some_and(|b|id.ancestor(b.level)!=b) {
                        continue;
                    }
                    let corner = [x * units, y * units];
                    let low = [corner[0] as f64 - margin[0], corner[1] as f64 - margin[1]];
                    let high = [(corner[0] + units) as f64 + margin[0], (corner[1] + units) as f64 + margin[1]];
                    if !touches([a[0] as f64, a[1] as f64], [b[0] as f64, b[1] as f64], low, high) {
                        continue;
                    }
                    let local = |p: [i64; 2]| [(p[0] - corner[0]) as i32, (p[1] - corner[1]) as i32];
                    let lines = tiles.entry(id).or_default();
                    match open.get_mut(&id) {
                        Some((line, last)) if *last + 1 == n => {
                            lines[*line].points.push(local(b));
                            if let Some(route) = &mut lines[*line].route {
                                route.along.push(on_route[n + 1]);
                            }
                            *last = n;
                        }
                        _ => {
                            lines.push(Line {
                                class: d.class,
                                surface: d.surface,
                                style: d.style,
                                lanes: d.lanes,
                                one_way: d.one_way,
                                basis: d.basis,
                                min_level: d.min_level,
                                width: d.width as f32,
                                shoulders: [d.shoulders[0] as f32, d.shoulders[1] as f32],
                                chain: way.chain,
                                lit: way.lit,
                                start: along[n] as f32,
                                points: vec![local(a), local(b)],
                                route: way.route.as_ref().map(|route| road::Route {
                                    key: route.key,
                                    speed: route.speed,
                                    volume: route.volume,
                                    along: vec![on_route[n], on_route[n + 1]],
                                }),
                            });
                            open.insert(id, (lines.len() - 1, n));
                        }
                    }
                }
            }
        }
    }
    // Chains are told apart within a tile only: numbered there from 0
    // in the order they appear, which is a byte where an id is four.
    // And lines in an order that keeps each near the one before it,
    // which is what their first points are stored against: by the cell
    // of a coarse grid they begin in, the cells in rows.
    for lines in tiles.values_mut() {
        let cell = |line: &Line| (line.points[0][1].div_euclid(UNITS / 16), line.points[0][0].div_euclid(UNITS / 16));
        lines.sort_by_key(|line| (cell(line), line.points[0]));
        let mut local: HashMap<u32, u32> = HashMap::new();
        for line in lines.iter_mut() {
            let next = local.len() as u32;
            line.chain = *local.entry(line.chain).or_insert(next);
            // Only a broken line shows where along its way it is.
            if !line.style.paint().lanes {
                line.start = 0.0;
            }
        }
    }
    tiles
}

#[cfg(test)]
mod tests {
    use super::*;
    use road::Jurisdiction;
    use road::rules::describe;

    fn way(id: i64, highway: &'static str, nodes: &[i64], points: &[(f64, f64)]) -> Way {
        let described = describe(&|key| (key == "highway").then_some(highway), Jurisdiction::UsCa).unwrap().unwrap();
        Way { id, described, nodes: nodes.to_vec(), points: points.to_vec(), chain: 0, lit: false, mapped_lit: None, tags: Default::default(), route: None }
    }

    #[test]
    fn ways_that_run_on_share_a_chain_and_a_junction_ends_it() {
        let p = [(37.0, -122.0); 3];
        let mut ways = vec![
            way(10, "primary", &[1, 2, 3], &p),
            way(11, "primary", &[3, 4, 5], &p),
            // Ends on node 5 too, but so does a third way: a junction.
            way(12, "primary", &[5, 6, 7], &p),
            way(13, "residential", &[5, 8, 9], &p),
            // Runs on from 13, but as another class.
            way(14, "service", &[9, 20, 21], &p),
            // Crosses 12 in its middle: no ends meet.
            way(15, "primary", &[30, 6, 31], &p),
        ];
        chain(&mut ways);
        // 10 and 11 are one way now, with every node once.
        assert_eq!(ways.len(), 5);
        assert_eq!((ways[0].id, ways[0].nodes.as_slice(), ways[0].points.len()), (10, &[1, 2, 3, 4, 5][..], 5));
        let mut distinct: Vec<u32> = ways.iter().map(|way| way.chain).collect();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), 5);
    }

    #[test]
    fn a_way_is_in_every_tile_it_comes_near_and_runs_on_across_their_edge() {
        // A street running east across the edge between two tiles of
        // level 13, 20 m north of the corner they share with the tiles
        // to their south.
        let tile = TileId::containing(13, 37.4611, -122.115);
        let (south, edge) = (tile.south(), tile.west() + tile.size());
        let lat = south + 20.0 / metres_per_degree(south)[1];
        let lon = |metres: f64| edge + metres / metres_per_degree(lat)[0];
        let points: Vec<(f64, f64)> = [-500.0, -100.0, 30.0, 400.0].map(|m| (lat, lon(m))).to_vec();
        let ways = [way(1, "residential", &[1, 2, 3, 4], &points)];
        let (roots, blocks) = (BTreeSet::from([tile.ancestor(7)]), BTreeSet::from([tile.ancestor(8)]));
        let region = Region { root_level: 7, roots: &roots, block_level: 8, blocks: &blocks };
        let tiles = cut(&ways, 13, &region);
        // The two tiles it is in and, since the shader's reach is more
        // than 20 m, the two south of them.
        let mut ids: Vec<TileId> = tiles.keys().copied().collect();
        ids.sort();
        let east = TileId { x: tile.x + 1, ..tile };
        let below = |id: TileId| TileId { y: id.y - 1, ..id };
        assert_eq!(ids, vec![below(tile), tile, below(east), east]);
        // Straight, so two points; whole in both, so the same distance
        // along at the same place.
        let (west_line, east_line) = (&tiles[&tile][0], &tiles[&east][0]);
        assert_eq!((west_line.points.len(), west_line.start), (2, 0.0));
        assert_eq!(west_line.points[0][0] - UNITS, east_line.points[0][0]);
        assert_eq!(west_line.points[1][1], east_line.points[1][1]);
        // Not at a level coarser than its class is held at.
        assert!(cut(&ways, 10, &region).is_empty());
    }

    #[test]
    fn segments_touch_the_boxes_they_cross() {
        let (low, high) = ([0.0, 0.0], [10.0, 10.0]);
        assert!(touches([-5.0, 5.0], [15.0, 5.0], low, high));
        assert!(touches([-5.0, -5.0], [5.0, 5.0], low, high));
        assert!(!touches([-5.0, 8.0], [3.0, 16.0], low, high));
        assert!(!touches([11.0, 0.0], [11.0, 10.0], low, high));
        assert!(touches([10.0, 0.0], [10.0, 10.0], low, high));
    }
}
