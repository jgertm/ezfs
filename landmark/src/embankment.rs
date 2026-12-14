//! The terrain shaped to the roads at the decks of the map: the
//! embankments a deck's approaches and the roads that join them stand
//! on, and the ground under a deck kept below it. A carve
//! (`terrain::Carve`) of the samples of the terrain's finest level that
//! change, cut into the terrain the page draws (`tiler carve`).
//!
//! `carve(decks, terrain, level)` is a pure function of the planned
//! decks and the ground before the carve.
//!
//! # The rules
//!
//! | Where | The ground | From |
//! |---|---|---|
//! | Under a road on an embankment, and a cell either side | the roadway, crowned on the axis and falling each side as the deck does at its end; 2 % for a road that joins | AASHTO Green Book, 1.5 to 2 % crossfall; the cell either side is chosen, so that every triangle of the terrain under the road is on the roadway |
//! | Beside it | down from the roadway's edge at 1:2 to the ground, never lower than the ground; under water, the water | Caltrans Highway Design Manual, index 304.1, fill slopes 1:2 at the steepest; the side of a fill in water stays under it |
//! | Under a deck and a cell beside it, within a cell either side of an end the road runs on from | the roadway at that end, `END_BELOW` lower | chosen: the deck's roadway is drawn and the terrain's just under it, so that the two meet without a step |
//! | Under the rest of a deck | no higher than the deck's soffit less `UNDER_CLEAR` | chosen: nothing of the ground shows through the deck |
//! | Under a walled ramp | as it is, no higher than its roadway less `END_BELOW`; another roadway there as it asks | chosen: its walls stand on the ground the roads beside it keep |
//! | Within a cell beside a deck, where no other roadway is | no higher than the roadway's edge less `END_BELOW` | chosen: the terrain's triangles there reach under the deck |
//! | Under a road on its ground near a deck, and a cell either side: the rest of an approach, a road that joins it, a road beside the deck | as it is, no higher than a deck over it allows | chosen: an embankment beside it does not bury it |
//!
//! Where two roads ask for a sample, the road nearer to it sets it: on
//! a roadway, that road; beside two, the nearer edge, then the higher.
//! A road on its ground nearer than any raised roadway keeps its
//! ground, but where a raised approach of its own way, or the end of
//! the deck it runs onto, reaches: there that deck carries it up. The
//! two decks of a pair of one-way roads each have the other's approach
//! beside them. No embankment's side buries a roadway. Under a deck the
//! ground stays below the deck's soffit, embankment or not, but for a
//! roadway inside the deck, where two decks meet. A deck's end asks
//! only across the road that runs on from it (`Planned::approach`).
//!
//! The lattice has one sample in about 10 m. Where a raised road and a
//! road on its ground are within a cell of each other, it cannot hold
//! both: the road on its ground keeps its ground. A walled ramp carries
//! the raised road there (`crate::viaduct::ramps`); where none does,
//! the terrain between them is a slope, not a wall.

use std::collections::HashMap;

use glam::DVec2;
use terrain::{CarveSurface, TileId, metres_per_degree};

use crate::viaduct::{Corridor, FILL_SLOPE, Planned};

/// How far under a deck's roadway the ground is at the deck's ends, m:
/// chosen, more than the depth buffer confuses from a kilometre away.
pub const END_BELOW: f64 = 0.15;

/// How far below a deck's soffit the ground under it is kept, m: chosen.
pub const UNDER_CLEAR: f64 = 0.5;

/// The smallest change of the ground that is carved, m: chosen, the
/// terrain's own quantum.
const LEAST: f64 = 0.01;

/// The lattice of a level of the terrain: degrees between samples.
pub fn spacing(level: u8) -> f64 {
    TileId::size_at(level) / (terrain::GRID - 1) as f64
}

/// What the carve asks of one sample of the lattice.
#[derive(Clone, Copy, Debug, Default)]
struct Asked {
    /// The nearest roadway over it, if any is: how far it is outside
    /// that roadway's edges, m, 0 on it, and its height.
    top: Option<(f64, f64)>,
    /// The highest embankment side over it.
    side: f64,
    /// The lowest a deck over it allows.
    ceiling: f64,
    /// The lowest roadway of a deck over it, less `END_BELOW`: a roadway
    /// on the ground no higher than this is inside that deck, where the
    /// two meet, not under it.
    roof: f64,
    /// The lowest a deck beside it allows, where no roadway is on it.
    beside: f64,
    /// The nearest road on its ground over it: how far it is outside
    /// that road's edges, m; infinite where none is.
    kept: f64,
}

impl Asked {
    fn new() -> Asked {
        Asked { top: None, side: f64::NEG_INFINITY, ceiling: f64::INFINITY, roof: f64::INFINITY, beside: f64::INFINITY, kept: f64::INFINITY }
    }

    /// A roadway `outside` m outside its edges at height `h`: the
    /// nearer roadway, or the higher of two as near.
    fn road(&mut self, outside: f64, h: f64) {
        self.top = Some(match self.top {
            Some((o, t)) if o < outside - 1e-6 => (o, t),
            Some((o, t)) if o <= outside + 1e-6 => (o.min(outside), t.max(h)),
            _ => (outside, h),
        });
    }
}

/// Metres east and north from a point, both in degrees, in the plane
/// tangent there.
struct Plane {
    lat: f64,
    lon: f64,
    per: (f64, f64),
}

impl Plane {
    fn new(lat: f64, lon: f64) -> Plane {
        Plane { lat, lon, per: metres_per_degree(lat) }
    }
    fn to(&self, lat: f64, lon: f64) -> DVec2 {
        DVec2::new((lon - self.lon) * self.per.1, (lat - self.lat) * self.per.0)
    }
}

/// The samples of the lattice within a box, metres about a plane's
/// point: `(x, y)` from the antimeridian and the south pole.
fn samples(plane: &Plane, low: DVec2, high: DVec2, step: f64) -> impl Iterator<Item = (i64, i64)> {
    let (south, north) = (plane.lat + low.y / plane.per.0, plane.lat + high.y / plane.per.0);
    let (west, east) = (plane.lon + low.x / plane.per.1, plane.lon + high.x / plane.per.1);
    let (x0, x1) = (((west + 180.0) / step).floor() as i64, ((east + 180.0) / step).ceil() as i64);
    let (y0, y1) = (((south + 90.0) / step).floor() as i64, ((north + 90.0) / step).ceil() as i64);
    (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| (x, y)))
}

/// The nearest point of a line in the plane to each sample within
/// `reach` of it: the distance, the offset to the right, the segment
/// and the share of it. A sample behind the line's first point or past
/// its last is not near it. Each segment visits only the samples of its
/// own box, so that the cost goes with the line's area, not its box's.
fn nearest(plane: &Plane, line: &[DVec2], reach: f64, step: f64) -> HashMap<(i64, i64), (f64, f64, usize, f64)> {
    let mut best: HashMap<(i64, i64), (f64, f64, usize, f64)> = HashMap::new();
    let last = line.len() - 1;
    // Behind the first point and past the last, as their segments
    // point: not near the line, whichever segment is nearest.
    let first = (line[1] - line[0]).normalize_or_zero();
    let end = (line[last] - line[last - 1]).normalize_or_zero();
    let beyond = |q: DVec2| (q - line[0]).dot(first) < 0.0 || (q - line[last]).dot(end) > 0.0;
    for n in 0..last {
        let (a, b) = (line[n], line[n + 1]);
        let ab = b - a;
        let length = ab.length().max(1e-9);
        let along = ab / length;
        for (x, y) in samples(plane, a.min(b) - DVec2::splat(reach), a.max(b) + DVec2::splat(reach), step) {
            let q = plane.to(y as f64 * step - 90.0, x as f64 * step - 180.0);
            if beyond(q) {
                continue;
            }
            let t = (q - a).dot(ab) / (length * length);
            let t = t.clamp(0.0, 1.0);
            let foot = a + ab * t;
            let distance = (q - foot).length();
            if distance > reach || best.get(&(x, y)).is_some_and(|b| b.0 <= distance) {
                continue;
            }
            let offset = along.y * (q.x - foot.x) - along.x * (q.y - foot.y);
            best.insert((x, y), (distance, offset, n, t));
        }
    }
    best
}

/// What one deck asks of the samples, and what of it depends on the
/// other decks: each road on its ground keeps its ground only where no
/// raised corridor of one of its ways reaches.
struct Asks<'a> {
    asked: HashMap<(i64, i64), Asked>,
    /// A sample a road on its ground holds, how far outside its edges,
    /// m, and the road's ways.
    kept: Vec<((i64, i64), f64, &'a [i64])>,
    /// A sample a raised corridor's roadway or the cell either side of
    /// it reaches, and the corridor's ways.
    raised: Vec<((i64, i64), &'a [i64])>,
}

/// A corridor's samples: its embankment over each.
fn corridor<'a>(c: &'a Corridor, step: f64, out: &mut Asks<'a>) {
    let asked = &mut out.asked;
    let first = c.points[0];
    let plane = Plane::new(first[0], first[1]);
    let line: Vec<DVec2> = c.points.iter().map(|p| plane.to(p[0], p[1])).collect();
    let heights: Vec<f64> = c.points.iter().map(|p| p[2]).collect();
    // A cell either side of the roadway is roadway too.
    let cell = step * plane.per.0.max(plane.per.1);
    let [left, right] = [c.edges[0] - cell, c.edges[1] + cell];
    if c.ground {
        // A road on its ground: its roadway and a cell either side.
        for ((x, y), (_, offset, _, _)) in nearest(&plane, &line, left.abs().max(right.abs()), step) {
            if (left..=right).contains(&offset) {
                out.kept.push(((x, y), (c.edges[0] - offset).max(offset - c.edges[1]).max(0.0), &c.ways));
            }
        }
        return;
    }
    let tallest = heights.iter().copied().fold(f64::NEG_INFINITY, f64::max) - heights.iter().copied().fold(f64::INFINITY, f64::min);
    let spread = left.abs().max(right.abs()) + FILL_SLOPE * (tallest + 10.0);
    for ((x, y), (_, offset, n, t)) in nearest(&plane, &line, spread, step) {
        let height = heights[n] + (heights[n + 1] - heights[n]) * t;
        // Crowned on the axis, as the deck it meets is.
        let road = |o: f64| height + crate::girder::rise(c.fall, o);
        let entry = asked.entry((x, y)).or_insert_with(Asked::new);
        if (left..=right).contains(&offset) {
            let outside = (c.edges[0] - offset).max(offset - c.edges[1]).max(0.0);
            entry.road(outside, road(offset));
            out.raised.push(((x, y), &c.ways));
        } else {
            let edge = if offset < left { left } else { right };
            let h = road(edge) - (offset - edge).abs() / FILL_SLOPE;
            entry.side = entry.side.max(h);
        }
    }
}

/// A deck's samples: the ground under it.
fn deck<'a>(p: &'a Planned, ends: [bool; 2], step: f64, out: &mut Asks<'a>) {
    let asked = &mut out.asked;
    // The raised approaches from its ends: their ways run onto the deck.
    let raised: Vec<&'a [i64]> = p.grading.iter().filter(|c| c.at_deck && !c.ground).map(|c| c.ways.as_slice()).collect();
    let bridge = crate::girder::eased(&p.bridge, &p.plan);
    let length = bridge.length;
    let g = geodesy::from_ecef(bridge.frame(length / 2.0).position);
    let plane = Plane::new(g.lat.to_degrees(), g.lon.to_degrees());
    let cell = step * plane.per.0.max(plane.per.1);
    let line: Vec<DVec2> = bridge
        .sections
        .iter()
        .map(|s| {
            let g = geodesy::from_ecef(s.position());
            plane.to(g.lat.to_degrees(), g.lon.to_degrees())
        })
        .collect();
    if line.len() < 2 {
        return;
    }
    // How far onto the deck a cell of the lattice that the end's line
    // crosses reaches, at each end: a cell's extent along the axis there.
    let last = line.len() - 1;
    let onto = [line[1] - line[0], line[last] - line[last - 1]].map(|d| {
        let d = d.normalize_or_zero();
        d.x.abs() * step * plane.per.1 + d.y.abs() * step * plane.per.0
    });
    // A cell beyond the edges: the terrain's triangles there reach
    // under the deck.
    let reach = p.summary.edges[0].abs().max(p.summary.edges[1].abs()) + cell;
    let depth = p.plan.units.iter().map(|u| u.depth.value).fold(0.0, f64::max);
    let walled = |station: f64| p.plan.fills.iter().any(|f| f.walled.is_some() && (f.stations[0]..=f.stations[1]).contains(&station));
    for ((x, y), (_, offset, n, t)) in nearest(&plane, &line, reach, step) {
        let station = bridge.sections[n].station + t * (bridge.sections[n + 1].station - bridge.sections[n].station);
        // A cell past an end the road runs on from is the end's too, so
        // that no sample between the deck and its approach is left as
        // it was.
        let from = if ends[0] { -cell } else { 0.0 };
        let to = if ends[1] { length + cell } else { length };
        if !(from..=to).contains(&station) {
            continue;
        }
        let station = station.clamp(0.0, length);
        let ([left, right], crossfall) = crate::girder::across_plan(&bridge, &p.plan, station);
        if offset < left - cell || offset > right + cell {
            continue;
        }
        let beside = offset < left || offset > right;
        let roadway = bridge.height(station) + crate::girder::rise(crossfall, offset.clamp(left, right));
        let entry = asked.entry((x, y)).or_insert_with(Asked::new);
        // The end, across the road that runs on from it: the deck's other
        // ways and width beyond it may still be in the air there.
        let on_approach = (p.approach[0] - cell..=p.approach[1] + cell).contains(&offset);
        let near_end = on_approach && ((station <= onto[0] && ends[0]) || (station >= length - onto[1] && ends[1]));
        if near_end {
            // The end, every cell its line crosses, and a cell beside
            // it, as an approach's roadway.
            entry.road((left - offset).max(offset - right).max(0.0), roadway - END_BELOW);
            // A road on its ground that runs on from the end is raised
            // to it here.
            out.raised.extend(raised.iter().map(|&ways| ((x, y), ways)));
        } else if beside {
            // Beside the deck: no higher than its roadway's edge.
            entry.beside = entry.beside.min(roadway - END_BELOW);
        } else if walled(station) {
            // Under a walled ramp: anywhere below its roadway, as the
            // ground and the roads beside it have it; another roadway
            // there, as a track in its street, as that roadway asks.
            entry.ceiling = entry.ceiling.min(roadway - END_BELOW);
        } else {
            entry.ceiling = entry.ceiling.min(roadway - depth - UNDER_CLEAR);
            entry.roof = entry.roof.min(roadway - END_BELOW);
        }
    }
}

/// What one deck and its approaches ask of the samples they reach.
fn asks(p: &Planned, step: f64) -> Asks<'_> {
    let mut out = Asks { asked: HashMap::new(), kept: Vec::new(), raised: Vec::new() };
    for c in p.grading.iter().filter(|c| c.points.len() >= 2) {
        corridor(c, step, &mut out);
    }
    let ends = p.ground_ends;
    deck(p, ends, step, &mut out);
    out
}

/// The samples of the finest level `level` that the decks change, and
/// their heights above the ellipsoid there, m: `ground` gives the
/// terrain before the carve at a sample, and its share of water. A
/// sample of water is raised only under a roadway: an embankment's side
/// stays under the water. Sorted by row, then column.
pub fn carve(decks: &[&Planned], ground: &(dyn Fn(f64, f64) -> Option<(f64, f64)> + Sync), level: u8) -> Vec<(i64, i64, f64)> {
    let step = spacing(level);
    let mut asked: HashMap<(i64, i64), Asked> = HashMap::new();
    let all = laps::parallel::map(decks, |_, p| asks(p, step));
    // The ways a raised corridor carries over each sample: a road on its
    // ground keeps none of these, as its own deck raises it there.
    let mut raised: HashMap<(i64, i64), Vec<i64>> = HashMap::new();
    for (at, ways) in all.iter().flat_map(|a| &a.raised) {
        raised.entry(*at).or_default().extend_from_slice(ways);
    }
    for each in all {
        for (at, outside, ways) in each.kept {
            if raised.get(&at).is_some_and(|r| ways.iter().any(|w| r.contains(w))) {
                continue;
            }
            let entry = asked.entry(at).or_insert_with(Asked::new);
            entry.kept = entry.kept.min(outside);
        }
        for (at, a) in each.asked {
            let entry = asked.entry(at).or_insert_with(Asked::new);
            if let Some((outside, h)) = a.top {
                entry.road(outside, h);
            }
            entry.side = entry.side.max(a.side);
            entry.ceiling = entry.ceiling.min(a.ceiling);
            entry.roof = entry.roof.min(a.roof);
            entry.beside = entry.beside.min(a.beside);
            entry.kept = entry.kept.min(a.kept);
        }
    }
    let asked: Vec<((i64, i64), Asked)> = asked.into_iter().collect();
    let mut out: Vec<(i64, i64, f64)> = laps::parallel::map(&asked, |_, &((x, y), a)| {
        let (before, water) = ground(y as f64 * step - 90.0, x as f64 * step - 180.0)?;
        // A roadway and the cell either side of it, which hold it.
        let on_road = a.top.is_some();
        // Under a deck the ground stays below its soffit, whatever
        // embankment reaches there; but a roadway inside the deck, where
        // the two meet, stays on its roadway.
        // A road on its ground nearer than any raised roadway: no other
        // road's embankment buries it.
        let kept = a.kept.is_finite() && a.top.is_none_or(|(outside, _)| a.kept < outside - 1e-6);
        let h = match a.top {
            Some((outside, top)) if outside <= 0.0 && top <= a.roof => top,
            Some((outside, top)) if outside <= 0.0 => top.min(a.ceiling),
            _ if kept => before.min(a.beside).min(a.ceiling),
            Some((_, top)) => top.max(a.side).min(a.beside).min(a.ceiling),
            None => before.max(a.side).min(a.beside).min(a.ceiling),
        };
        if water > 0.0 && !on_road && h > before {
            return None;
        }
        ((h - before).abs() >= LEAST).then_some((x, y, h))
    })
    .into_iter()
    .flatten()
    .collect();
    out.sort_by_key(|&(x, y, _)| (y, x));
    out
}

/// The carve's surface: the samples as a list.
pub fn surface(nodes: &[(i64, i64, f64)], level: u8) -> CarveSurface {
    CarveSurface::Nodes {
        level,
        x: nodes.iter().map(|n| n.0).collect(),
        y: nodes.iter().map(|n| n.1).collect(),
        heights: nodes.iter().map(|n| (n.2 * 1000.0).round() as i32).collect(),
    }
}

/// The terrain as the page draws it after the carve, above the
/// ellipsoid, m: on the triangles of the finest level, each cell split
/// south-west to north-east (`terrain::height_at`), the carved samples
/// where there are and `ground` at the others.
pub fn drawn(carved: &HashMap<(i64, i64), f64>, ground: &dyn Fn(f64, f64) -> Option<f64>, level: u8, lat: f64, lon: f64) -> Option<f64> {
    let step = spacing(level);
    let (u, v) = ((lon + 180.0) / step, (lat + 90.0) / step);
    let (x, y) = (u.floor() as i64, v.floor() as i64);
    let (fu, fv) = (u - x as f64, v - y as f64);
    let at = |x: i64, y: i64| carved.get(&(x, y)).copied().or_else(|| ground(y as f64 * step - 90.0, x as f64 * step - 180.0));
    let (sw, ne) = (at(x, y)?, at(x + 1, y + 1)?);
    Some(if fu >= fv {
        let se = at(x + 1, y)?;
        sw + fu * (se - sw) + fv * (ne - se)
    } else {
        let nw = at(x, y + 1)?;
        sw + fv * (nw - sw) + fu * (ne - nw)
    })
}

/// How far a deck's end is moved to the terrain as drawn at most, m:
/// chosen, about what the lattice can leave between the two; further,
/// something else is wrong and the deck is left as planned.
pub const SETTLE: f64 = 1.0;

/// Each end of a deck that the road on the ground runs on from, set
/// `END_BELOW` over the terrain as drawn there (`drawn`), so that the
/// deck and the terrain meet without a step: the deck is eased to it
/// (`girder::eased`).
pub fn settle(p: &mut Planned, drawn: &dyn Fn(f64, f64) -> Option<f64>) {
    let length = p.bridge.length;
    for n in 0..2 {
        if !p.ground_ends[n] {
            continue;
        }
        let g = geodesy::from_ecef(p.bridge.frame(if n == 0 { 0.0 } else { length }).position);
        let Some(terrain) = drawn(g.lat.to_degrees(), g.lon.to_degrees()) else { continue };
        let h = terrain + END_BELOW;
        let end = &mut p.plan.ends[n];
        if (h - end.value).abs() <= SETTLE && (h - end.value).abs() > 1e-3 {
            end.source = format!("{}, set {:.2} m over the terrain as drawn after the carve", end.source, END_BELOW);
            end.value = h;
        }
    }
    let eased = crate::girder::eased(&p.bridge, &p.plan);
    p.summary.ends = [[eased.height(0.0), p.plan.ends[0].value], [eased.height(length), p.plan.ends[1].value]];
}
