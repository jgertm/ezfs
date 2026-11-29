//! A bridge of the map made into a girder bridge: from a deck as the
//! map, the terrain, the inventory and perhaps lidar have it
//! (`crate::span`), the description `crate::girder` makes a shape of,
//! and the plan with every number that description leaves open.
//!
//! `plan(spans, span, planned)` is a pure function; the build runs it
//! for every deck of a region (`modeller spans`), in an order that has
//! each deck's neighbours planned first where it meets them in the air
//! or passes over them.
//!
//! # The rules
//!
//! Each number of the plan is `measured` (lidar), `inventory` (the
//! National Bridge Inventory) or `rule`, as the Dumbarton Bridge's are,
//! and the summary (`Summary`) says which and why.
//!
//! | What | Rule | From |
//! |---|---|---|
//! | What the deck carries, how wide | each way by `road::rules` from its tags | the map; the rules' own sources |
//! | Deck width | the ways' widths side by side, and a barrier's foot each side; the inventory's deck width (item 52) where one record is this deck's alone and agrees within half | chosen; item 52 |
//! | Height at the ends | the terrain's at each end, where the road on the ground is drawn; another deck's where the deck ends on it in the air | the terrain as built |
//! | Height between, with lidar | the survey's, eased to the ends over `girder::EASE` | lidar |
//! | Height between, without | the straight line between the ends, raised where it must clear what passes under: a parabola about each such crossing, as high as the clearance needs and as wide as a grade of 6 % (2 % for a railway) allows, no wider than the ends | chosen |
//! | Clearance over a freeway, an expressway, a ramp or a primary road | 16.5 ft in California, 16 ft elsewhere | Caltrans Highway Design Manual, index 309.2; AASHTO Green Book, as FHWA-SA-07-011 gives it |
//! | Clearance over other roads | 15 ft in California, 14 ft elsewhere | the same |
//! | Clearance over a railway | 22.5 ft in California, 23 ft elsewhere | California PUC General Order 26-D; AREMA Manual for Railway Engineering, chapter 28 |
//! | Clearance over a path | 10 ft | AASHTO Guide for the Development of Bicycle Facilities, 2012, 5.2.5 |
//! | Clearance over water | 1 m over a river or canal, 0.5 m over a stream, a drain or a ditch, above the terrain's surface there | chosen |
//! | Clearance where the inventory has one | item 54B, over the road or railway item 54A says | the inventory |
//! | How many spans | the inventory's (items 45 and 46); without, one for each 30 m of a girder deck, 12 m of a slab's, a railway's 25 m | chosen |
//! | Where the piers are | equally spaced, then each moved out of what passes under, to the nearer side of it and a metre on, and dropped where that leaves two closer than 3 m | chosen |
//! | Depth of the girders | AASHTO's share of the longest span by the inventory's material and design; without, as prestressed concrete girders of simple spans | AASHTO LRFD table 2.5.2.6.3-1 |
//! | Crossfall | 2 % down from the axis each side; where a second carriageway or a path is on the deck, what makes it meet its own ground at the ends, at most 4 % | AASHTO Green Book, 1.5 to 2 %; the meeting is chosen |
//! | Barriers | at both edges the 32 in safety shape; between carriageways going opposite ways, one more; on a footway's or cycleway's deck a railing of 42 in | AASHTO Roadside Design Guide; AASHTO LRFD 13.8.1 |
//! | Paint | the lines `road::rules::lines` paints the ways with on the ground, so that the lines run on | `road::rules` |
//! | Columns, footings, abutments | as the Dumbarton Bridge's: `crate::girder` | chosen |
//!
//! What this does not make: towers, cables, trusses, arches, the
//! machinery of a movable span. A deck of the map whose structure is
//! one of those (`Span::structure`, or the inventory's design) is made
//! a girder deck all the same, and the summary says so.

use std::collections::HashMap;

use geodesy::Geodetic;
use glam::DVec3;
use road::rules::{self, Colour, Described};
use road::{Class, Jurisdiction};
use serde::{Deserialize, Serialize};

use crate::bridge::{self, Beside, Bridge, LidarSource, OsmSource, Section, Sources};
use crate::girder::{self, Barrier, Basis, Footing, Marking, Material, Paint, Pier, Plan, Shape, Sourced, Unit, sourced};
use crate::span::{End, Span, Spans, Under};

const FOOT: f64 = 0.3048;

/// The highest a deck carried on over its road may stand over the drawn
/// ground and be taken for an embankment the terrain has smoothed away,
/// m: chosen, twice what the 10 m samples take off an embankment's crest
/// where the lidar shows it. Higher, it stands on piers.
pub const FILL_HIGHEST: f64 = 3.0;

/// An embankment's side slope, horizontal to vertical: Caltrans Highway
/// Design Manual, index 304.1, "1:2 maximum" for fill slopes.
pub const FILL_SLOPE: f64 = 2.0;

/// How far a deck's roadway is below another's where it leaves it in the
/// air and the two overlap, m: chosen, enough for the depth buffer to
/// tell them apart from kilometres away and less than a pixel there.
pub const UNDER: f64 = 0.05;

/// The shortest deck that is made, m: chosen.
pub const MIN_LENGTH: f64 = 3.0;

/// The foot of the safety-shape barrier at a road deck's edges, m:
/// `girder`'s rule.
const BARRIER_FOOT: f64 = 0.45;
/// A pedestrian railing's foot, m: chosen.
const RAILING_FOOT: f64 = 0.15;

/// What a deck has planned that the tests and the build's report read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub id: i64,
    pub name: String,
    /// What it carries: the first way's class.
    pub carries: String,
    /// The deck as made, m: from its beginning to its end.
    pub length: f64,
    /// Where it begins and ends on the span's axis (`Span::axis`), m:
    /// the mapped bridge, carried on over the road beyond where it must
    /// be to come down to it.
    pub deck: [f64; 2],
    /// Its edges, offsets from the axis, m.
    pub edges: [f64; 2],
    pub width: Sourced<f64>,
    pub spans: Sourced<u32>,
    pub piers: Vec<f64>,
    pub depth: Sourced<f64>,
    /// Where its heights are from: `measured` where lidar had them.
    pub heights: Basis,
    /// The engineering drawing when a published profile supplies the deck.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_source: Option<String>,
    /// The roadway's height on the axis at each end, as made (eased to
    /// what it meets, `girder::eased`) and as what it meets, above the
    /// ellipsoid, m.
    pub ends: [[f64; 2]; 2],
    /// Where it runs on fill, from and to, m, by its own stations.
    #[serde(default)]
    pub fills: Vec<[f64; 2]>,
    /// Where lidar set its heights: how far they are from those the
    /// rules would have given over the mapped bridge, m, on average and
    /// at most.
    #[serde(default)]
    pub surveyed_off: Option<[f64; 2]>,
    /// The steepest grade of the deck, as a share.
    pub grade: f64,
    pub crossings: Vec<Cleared>,
    /// The inventory's structure number, if a record is its.
    pub inventory: Option<String>,
    /// What the map or the inventory says it is that is not made.
    pub unmade: Option<String>,
}

/// A crossing as planned.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cleared {
    pub station: f64,
    pub way: i64,
    pub what: String,
    /// The top of what passes under, above the ellipsoid, m.
    pub under: f64,
    /// The soffit above it: the roadway on the axis less the girders'
    /// depth, above the ellipsoid, m.
    pub soffit: f64,
    /// The clearance asked for, m, and where from.
    pub clearance: Sourced<f64>,
}

/// A deck made: its description, plan and summary.
#[derive(Clone, Debug)]
pub struct Planned {
    pub bridge: Bridge,
    pub plan: Plan,
    pub summary: Summary,
}

/// A line of the map on the ellipsoid, for stations and offsets.
struct Line {
    feet: Vec<DVec3>,
    stations: Vec<f64>,
}

impl Line {
    fn new(axis: &[[f64; 2]]) -> Line {
        let feet: Vec<DVec3> = axis.iter().map(|p| geodesy::to_ecef(Geodetic::from_degrees(p[0], p[1], 0.0))).collect();
        let mut stations = vec![0.0];
        for pair in feet.windows(2) {
            stations.push(stations[stations.len() - 1] + pair[0].distance(pair[1]));
        }
        Line { feet, stations }
    }

    /// The point of the ellipsoid on the line at a station, and the
    /// level way along there; beyond the ends, the end pieces carried on.
    fn at(&self, station: f64) -> (DVec3, DVec3) {
        let n = self.stations.partition_point(|&s| s <= station).clamp(1, self.stations.len() - 1) - 1;
        let (a, b) = (self.feet[n], self.feet[n + 1]);
        let t = (station - self.stations[n]) / (self.stations[n + 1] - self.stations[n]).max(1e-9);
        let g = geodesy::from_ecef(a.lerp(b, t));
        let foot = geodesy::to_ecef(Geodetic { height: 0.0, ..g });
        let up = bridge::up(g);
        let chord = b - a;
        (foot, (chord - up * chord.dot(up)).normalize())
    }
}

/// The clearance a deck must leave over what passes under: the
/// module's table.
fn clearance(what: &str, jurisdiction: Jurisdiction) -> Sourced<f64> {
    let california = jurisdiction == Jurisdiction::UsCa;
    let rule = |feet: f64, source: &str| sourced(feet * FOOT, Basis::Rule, source);
    match what {
        "motorway" | "trunk" | "ramp" | "primary" if california => rule(16.5, "Caltrans Highway Design Manual, index 309.2: 16.5 ft over freeways, expressways and state highways"),
        "motorway" | "trunk" | "ramp" | "primary" => rule(16.0, "AASHTO Green Book, as FHWA-SA-07-011 gives it: 16 ft over freeways and arterials"),
        "rail" | "light rail" if california => rule(22.5, "California PUC General Order 26-D: 22.5 ft over the top of rail"),
        "rail" | "light rail" => rule(23.0, "AREMA Manual for Railway Engineering, chapter 28: 23 ft over the top of rail"),
        "footway" | "cycleway" | "path" => rule(10.0, "AASHTO Guide for the Development of Bicycle Facilities, 2012, 5.2.5: 10 ft over a shared use path"),
        "river" | "canal" => sourced(1.0, Basis::Rule, "chosen: 1 m above the terrain's water surface"),
        "stream" | "drain" | "ditch" => sourced(0.5, Basis::Rule, "chosen: 0.5 m above the terrain's bed"),
        _ if california => rule(15.0, "Caltrans Highway Design Manual, index 309.2: 15 ft over other roads"),
        _ => rule(14.0, "AASHTO Green Book, as FHWA-SA-07-011 gives it: 14 ft over collectors and local roads"),
    }
}

/// What a way of the deck is, by `road::rules`.
fn described(tags: &std::collections::BTreeMap<String, String>, jurisdiction: Jurisdiction) -> Result<Described, String> {
    let tag = |key: &str| tags.get(key).map(|v| v.as_str());
    match rules::describe(&tag, jurisdiction) {
        Ok(Some(d)) => Ok(d),
        other => Err(format!("a way that is not drawn: {other:?}")),
    }
}

/// The deck's edges, offsets from the axis, m, and where from: the
/// module's table. The paver cuts the ways it carries to the same.
pub fn edges(span: &Span, spans: &Spans) -> Result<([f64; 2], Sourced<f64>), String> {
    let jurisdiction = Jurisdiction::named(&spans.jurisdiction)?;
    if !span.girder_runs.is_empty() {
        let width = span.girder_runs.iter().map(|run| run.section.width).fold(0., f64::max);
        return Ok(([-width / 2., width / 2.], sourced(width, Basis::Inventory, "widest drawn carriageway section")));
    }
    if let Some(floor) = &span.floor {
        return Ok(([-floor.width / 2., floor.width / 2.], sourced(floor.width, Basis::Measured, &floor.source)));
    }
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    let mut paths_only = true;
    for way in &span.ways {
        let d = described(&way.tags, jurisdiction)?;
        low = low.min(way.offset - d.width / 2.0);
        high = high.max(way.offset + d.width / 2.0);
        paths_only &= matches!(d.class, Class::Footway | Class::Cycleway | Class::Path);
    }
    let foot = if paths_only { RAILING_FOOT } else { BARRIER_FOOT };
    let by_rule = high - low + 2.0 * foot;
    let shared = span.inventory.as_ref().is_some_and(|m| spans.spans.iter().filter(|s| s.inventory.as_ref().is_some_and(|o| o.record.structure_number == m.record.structure_number)).count() > 1);
    match &span.inventory {
        Some(m) if !shared && m.record.deck_width > 0.0 && (0.67..=1.5).contains(&(m.record.deck_width / by_rule)) => {
            let middle = (low + high) / 2.0;
            let w = m.record.deck_width;
            Ok(([middle - w / 2.0, middle + w / 2.0], sourced(w, Basis::Inventory, format!("National Bridge Inventory, item 52, structure {}", m.record.structure_number.trim()))))
        }
        _ => Ok((
            [low - foot, high + foot],
            sourced(by_rule, Basis::Rule, format!("the ways' widths by road::rules side by side, and {foot} m of {} each side", if paths_only { "railing" } else { "barrier" })),
        )),
    }
}

/// The order to plan decks in: each after those it ends on or passes
/// over. Where two decks would wait on each other, the one with the
/// smaller id goes first and the other meets the terrain instead.
pub fn order(spans: &Spans) -> Vec<usize> {
    let index: HashMap<i64, usize> = spans.spans.iter().enumerate().map(|(n, s)| (s.id, n)).collect();
    let needs = |n: usize| -> Vec<usize> {
        let s = &spans.spans[n];
        let ends = s.ends.iter().filter_map(|e| match e {
            End::Deck { span, .. } => index.get(span).copied(),
            _ => None,
        });
        let under = s.crossings.iter().filter_map(|c| match c.under {
            Under::Deck { span, .. } => index.get(&span).copied(),
            _ => None,
        });
        ends.chain(under).filter(|&m| m != n).collect()
    };
    // Depth first, marking those on the way so that a ring is broken.
    let mut state = vec![0u8; spans.spans.len()];
    let mut out = Vec::with_capacity(spans.spans.len());
    for start in 0..spans.spans.len() {
        if state[start] != 0 {
            continue;
        }
        let mut stack = vec![(start, false)];
        while let Some((n, done)) = stack.pop() {
            if done {
                state[n] = 2;
                out.push(n);
                continue;
            }
            if state[n] != 0 {
                continue;
            }
            state[n] = 1;
            stack.push((n, true));
            for m in needs(n) {
                if state[m] == 0 {
                    stack.push((m, false));
                }
            }
        }
    }
    out
}

/// The share of the longest span the girders are deep, by the
/// inventory's codes, or AASHTO's row for prestressed girders of simple
/// spans.
fn depth_of(span: &Span, longest: f64) -> (Sourced<f64>, Material) {
    let structure = span.inventory.as_ref().map(|m| &m.record.main);
    let (ratio, what) = structure.map_or(girder::depth_ratio("", ""), |s| girder::depth_ratio(&s.material_code, &s.design_code));
    let material = match structure.map(|s| s.material_code.as_str()) {
        Some("3" | "4") => Material::PaintedSteel,
        _ => Material::Concrete,
    };
    let basis = if structure.is_some() { Basis::Inventory } else { Basis::Rule };
    // Not under a slab's 0.3 m, whatever the span.
    (sourced((ratio * longest).max(0.3), basis, format!("AASHTO LRFD Bridge Design Specifications, table 2.5.2.6.3-1: {what}, here {longest:.1} m")), material)
}

fn is_slab(span: &Span) -> bool {
    span.inventory.as_ref().is_some_and(|m| m.record.main.design_code == "01")
}

/// Where the piers go: `count` equal spans, each pier moved out of what
/// passes under to the nearer side of it.
fn piers_for(length: f64, count: u32, keep_out: &[[f64; 2]]) -> Vec<f64> {
    const MARGIN: f64 = 1.0;
    const CLOSEST: f64 = 3.0;
    let blocked = |s: f64| keep_out.iter().any(|k| s > k[0] - MARGIN && s < k[1] + MARGIN);
    let mut out: Vec<f64> = Vec::new();
    for k in 1..count {
        let ideal = length * k as f64 / count as f64;
        let mut at = ideal;
        if blocked(at) {
            // The nearest place that is not, among the sides of what
            // blocks.
            let mut options: Vec<f64> = keep_out.iter().flat_map(|k| [k[0] - MARGIN - 0.01, k[1] + MARGIN + 0.01]).filter(|&s| s > CLOSEST && s < length - CLOSEST && !blocked(s)).collect();
            options.sort_by(|a, b| (a - ideal).abs().total_cmp(&(b - ideal).abs()));
            match options.first() {
                Some(&s) => at = s,
                None => continue,
            }
        }
        if at > CLOSEST && at < length - CLOSEST && out.iter().all(|&o| (o - at).abs() >= CLOSEST) {
            out.push(at);
        }
    }
    out.sort_by(f64::total_cmp);
    out
}

/// The height of a deck made before this one, at a point: its eased
/// roadway's there, with its crossfall.
fn height_on(planned: &Planned, point: DVec3) -> Option<f64> {
    let bridge = girder::eased(&planned.bridge, &planned.plan);
    let (station, offset, _) = bridge.locate(point, 200.0)?;
    let (_, crossfall) = girder::across(&bridge, station.clamp(0.0, bridge.length));
    Some(bridge.height(station.clamp(0.0, bridge.length)) + girder::rise(crossfall, offset))
}

/// Where a made deck is in plan, for the roads: a road on the ground is
/// not drawn under it where it carries that road (`paver`).
pub struct Footprint {
    line: Line,
    deck: [f64; 2],
    edges: [f64; 2],
}

impl Footprint {
    pub fn new(span: &Span, summary: &Summary) -> Footprint {
        Footprint { line: Line::new(&span.axis), deck: summary.deck, edges: summary.edges }
    }

    /// Whether a point given in degrees is on the deck, within `margin`
    /// metres of its edges.
    pub fn contains(&self, lat: f64, lon: f64, margin: f64) -> bool {
        let p = geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.0));
        let up = bridge::up(Geodetic::from_degrees(lat, lon, 0.0));
        let last = self.line.feet.len() - 2;
        (0..=last).any(|n| {
            let (a, b) = (self.line.feet[n], self.line.feet[n + 1]);
            let chord = b - a;
            let along = (chord - up * chord.dot(up)).normalize_or_zero();
            let length = chord.dot(along).max(1e-9);
            let t = (p - a).dot(along) / length;
            if !(0.0..=1.0).contains(&t) && !(n == 0 && t < 0.0) && !(n == last && t > 1.0) {
                return false;
            }
            let station = self.line.stations[n] + t * (self.line.stations[n + 1] - self.line.stations[n]);
            let offset = (p - a.lerp(b, t)).dot(along.cross(up));
            station >= self.deck[0] && station <= self.deck[1] && offset >= self.edges[0] - margin && offset <= self.edges[1] + margin
        })
    }
}

/// What a crossing asks of the deck over it: where it is on the axis,
/// how far either side it reaches, and the height the roadway must be
/// at over it, above the ellipsoid, m.
#[derive(Clone)]
struct Need {
    at: f64,
    reach: f64,
    height: f64,
}

/// The heights the clearances ask for: over each crossing as high as it
/// needs and a section either side, and from there down at `grade`.
fn tent(needs: &[Need], step: f64, grade: f64, s: f64) -> f64 {
    needs
        .iter()
        .map(|n| n.height - grade * ((s - n.at).abs() - n.reach - step).max(0.0))
        .fold(f64::NEG_INFINITY, f64::max)
}

/// Where a deck must end to come down to the ground at `grade` from what
/// it clears: from the mapped end outwards, the first station where the
/// heights the clearances ask for are no higher than the ground; at the
/// end of what was followed of the road if none is. Only stations where
/// the terrain was sampled, every `step` from the axis's beginning, are
/// tried, and its end: between them the ground is known only straight
/// between samples, which on an embankment is decimetres off.
fn landing(needs: &[Need], step: f64, grade: f64, ground: impl Fn(f64) -> f64, from: f64, to: f64, backwards: bool) -> f64 {
    // The mapped end may be a rounding beyond the axis's.
    let from = if backwards { from.max(to) } else { from.min(to) };
    if tent(needs, step, grade, from) <= ground(from) {
        return from;
    }
    let candidates: Vec<f64> = if backwards {
        let first = (from / step).floor() as i64;
        (0..=first).rev().map(|k| k as f64 * step).chain(std::iter::once(to)).collect()
    } else {
        let first = (from / step).ceil() as i64;
        let last = (to / step).floor() as i64;
        (first..=last).map(|k| k as f64 * step).chain(std::iter::once(to)).collect()
    };
    candidates.into_iter().find(|&s| tent(needs, step, grade, s) <= ground(s)).unwrap_or(to)
}

/// The plan of one deck. `planned` has the decks it meets or passes
/// over, where they could be planned first (`order`).
pub fn plan(spans: &Spans, span: &Span, planned: &HashMap<i64, Planned>) -> Result<Planned, String> {
    let jurisdiction = Jurisdiction::named(&spans.jurisdiction)?;
    let step = spans.step;
    let [m0, m1] = span.mapped;
    // Less than a few metres is a mark on the map, not a deck: the road
    // is drawn across it on the ground.
    if m1 - m0 < MIN_LENGTH {
        return Err(format!("deck {}: {:.2} m long", span.id, m1 - m0));
    }
    let line = Line::new(&span.axis);
    let ways: Vec<(Described, &crate::span::Way)> = span.ways.iter().map(|w| {
        let mut road = described(&w.tags, jurisdiction)?;
        if let Some(floor) = &span.floor {
            road.width = floor.paved_width;
        }
        Ok((road, w))
    }).collect::<Result<_, String>>()?;
    let first = ways[0].0;
    let railway = first.class.is_railway();
    let paths_only = ways.iter().all(|(d, _)| matches!(d.class, Class::Footway | Class::Cycleway | Class::Path));
    let (edges, width) = edges(span, spans)?;
    let ground = |s: f64| span.ground_at(s, step);
    let point = |station: f64, height: f64| {
        let (foot, along) = line.at(station);
        let up = bridge::up(geodesy::from_ecef(foot));
        let point = foot + up * height;
        let offsets = &span.truss_offsets;
        if offsets.is_empty() {
            return point;
        }
        let i = offsets.partition_point(|p| p[0] < station).clamp(1, offsets.len() - 1);
        let (a, b) = (offsets[i - 1], offsets[i]);
        let t = ((station - a[0]) / (b[0] - a[0])).clamp(0., 1.);
        point + along.cross(up) * (a[1] + t * (b[1] - a[1]))
    };
    // The mapped ends: the ground, or a deck in the air.
    let mapped_end = |n: usize| -> (Sourced<f64>, bool) {
        let station = span.mapped[n];
        match &span.ends[n] {
            End::Portal { height } => (sourced(*height, Basis::Measured, "lidar pavement at the mapped tunnel mouth"), false),
            End::Ground { height } => (sourced(*height, Basis::Measured, "the terrain the road is drawn on, at the deck's end"), true),
            End::Deck { span: other, .. } => match planned.get(other).and_then(|p| height_on(p, point(station, ground(station)))) {
                Some(h) => (sourced(h, Basis::Rule, format!("the roadway of deck {other}, which this one leaves or joins in the air")), false),
                None => (sourced(ground(station), Basis::Rule, format!("deck {other}, which it meets in the air, is not planned before it: the terrain at the end")), true),
            },
        }
    };
    let mapped_ends = [mapped_end(0), mapped_end(1)];
    let surveyed = !span.surveyed.is_empty();
    let grade_limit = if railway { 0.02 } else { 0.06 };
    let typical = if railway { 25.0 } else if is_slab(span) { 12.0 } else { 30.0 };

    // What passes under: the clearance each asks for.
    let mut asked: Vec<(usize, f64, Sourced<f64>)> = Vec::new();
    for (n, c) in span.crossings.iter().enumerate() {
        let under = match &c.under {
            Under::Ground { height } => *height,
            Under::Deck { span: other, station } => match planned.get(other) {
                // Its station is on the mapped bridge's own line.
                Some(p) => girder::eased(&p.bridge, &p.plan).height(*station + spans.get(*other).map_or(0.0, |o| o.mapped[0]) - p.summary.deck[0]),
                None => continue,
            },
        };
        let what = c.what.trim_start_matches("deck of ");
        let mut clear = clearance(what, jurisdiction);
        // Item 54B is coded 99.99 where nothing restricts the clearance;
        // one of less than 2 m is no road's.
        if let Some(m) = &span.inventory
            && let Some(c54) = m.under_clearance.filter(|c| (2.0..30.0).contains(c))
        {
            let road = !matches!(what, "rail" | "light rail" | "river" | "stream" | "canal" | "drain" | "ditch");
            let rail = matches!(what, "rail" | "light rail");
            if (m.under_reference == "H" && road) || (m.under_reference == "R" && rail) {
                clear = sourced(c54, Basis::Inventory, format!("National Bridge Inventory, item 54B, structure {}", m.record.structure_number.trim()));
            }
        }
        asked.push((n, under, clear));
    }

    // Where the deck ends, its piers and its girders' depth, which
    // depend on each other: the depth on the spans, the spans on where
    // the deck ends, and that on the depth. Twice round settles it.
    // The mapped bridge's spans are the inventory's, or one for each
    // `typical` metres; where the deck is carried on over the road
    // beyond, it has a span for each `typical` metres more.
    let span_count = |[s0, s1]: [f64; 2]| -> (u32, Sourced<u32>) {
        let carried = (m0 - s0).max(0.0) + (s1 - m1).max(0.0);
        let more = (carried / typical).round() as u32;
        let extra = if more > 0 { format!(", and {more} over the road it is carried on over") } else { String::new() };
        match &span.inventory {
            Some(m) if m.record.spans() > 0 => (
                m.record.spans() + more,
                sourced(m.record.spans() + more, Basis::Inventory, format!("National Bridge Inventory, items 45 and 46, structure {}{extra}", m.record.structure_number.trim())),
            ),
            _ => {
                let n = (((m1 - m0) / typical).round() as u32).max(1) + more;
                (n, sourced(n, Basis::Rule, format!("chosen: a span for each {typical:.0} m{extra}")))
            }
        }
    };
    let run_at = |station: f64| {
        let runs = &span.girder_runs;
        let i = runs.partition_point(|run| run.stations[1] < station);
        runs.get(i.min(runs.len().saturating_sub(1)))
    };
    let layout = |[s0, s1]: [f64; 2]| {
        let length = s1 - s0;
        if let Some(first) = span.girder_runs.first() {
            let mut cuts = vec![0.];
            for run in &span.girder_runs {
                for i in 0..=run.bays {
                    let s = run.stations[0] + (run.stations[1] - run.stations[0]) * f64::from(i) / f64::from(run.bays);
                    if s > s0 + 0.5 && s < s1 - 0.5 && s - s0 - cuts.last().unwrap() > 0.5 {
                        cuts.push(s - s0);
                    }
                }
            }
            let piers = cuts[1..].to_vec();
            cuts.push(length);
            let longest = cuts.windows(2).map(|w| w[1] - w[0]).fold(0., f64::max);
            let source = "published girder elevation and cross sections";
            return (piers, cuts, longest, sourced(first.section.depth, Basis::Inventory, source),
                Material::Concrete, sourced(0, Basis::Inventory, source));
        }
        let keep_out: Vec<[f64; 2]> = span.crossings.iter().map(|c| [c.station - c.reach - s0, c.station + c.reach - s0]).collect();
        let (count, source) = span_count([s0, s1]);
        let mut piers = piers_for(length, count, &keep_out);
        let mut cuts = vec![0.0];
        cuts.extend(&piers);
        cuts.push(length);
        let longest = cuts.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
        let (mut depth, material) = depth_of(span, longest);
        if let Some(floor) = &span.floor {
            depth = sourced(floor.depth, Basis::Measured, &floor.source);
        }
        if !span.suspended.is_empty() || span.truss_range.is_some() {
            piers.retain(|p| !span.suspended.iter().chain(span.truss_range.iter()).any(|r| r[0] <= s0+*p && s0+*p <= r[1]));
            piers.extend(span.supports.iter().copied().filter(|p| s0 < *p && *p < s1).map(|p| p-s0));
            piers.sort_by(f64::total_cmp);
            cuts.clear();
            cuts.push(0.);
            cuts.extend(&piers);
            cuts.push(length);
        }
        let longest = cuts.windows(2).map(|w| w[1]-w[0]).fold(0.,f64::max);
        (piers, cuts, longest, depth, material, source)
    };
    // The girders are as deep as the mapped bridge's spans ask: a deck
    // carried on over the road beyond has spans of `typical` there.
    let (_, _, _, depth, material, _) = layout([m0, m1]);
    let rule_needs: Vec<Need> = asked.iter().map(|(n, under, clear)| Need { at: span.crossings[*n].station, reach: span.crossings[*n].reach, height: under + clear.value + run_at(span.crossings[*n].station).map_or(depth.value, |run| run.section.depth) }).collect();
    // A surveyed deck is held to its survey, and from the ends of that
    // comes down to its road at the grade as one by rule does.
    let needs: Vec<Need> = if surveyed {
        let (first, last) = (span.surveyed[0], span.surveyed[span.surveyed.len() - 1]);
        vec![Need { at: first[0], reach: -step, height: first[1] }, Need { at: last[0], reach: -step, height: last[1] }]
    } else {
        rule_needs.clone()
    };
    let extent = {
        [
            if mapped_ends[0].1 { landing(&needs, step, grade_limit, ground, m0, 0.0, true) } else { m0 },
            if mapped_ends[1].1 { landing(&needs, step, grade_limit, ground, m1, span.length, false) } else { m1 },
        ]
    };
    let [s0, s1] = extent;
    let length = s1 - s0;
    // The heights the deck meets at its ends.
    let ends: [Sourced<f64>; 2] = [0, 1].map(|n| {
        let at = extent[n];
        if at == span.mapped[n] {
            mapped_ends[n].0.clone()
        } else {
            sourced(ground(at), Basis::Measured, format!("the terrain the road is drawn on, {:.1} m beyond the mapped bridge, where the deck comes down to it at {:.0} %", (at - span.mapped[n]).abs(), grade_limit * 100.0))
        }
    });

    // Where a deck leaves another in the air, a ramp from a viaduct,
    // the two overlap until this one's edge clears the other's: there
    // its roadway is `UNDER` below the other's, so that the other's is
    // drawn and the two do not fight for depth, and its barriers begin
    // where it leaves.
    let overlap = |n: usize| -> f64 {
        let End::Deck { span: other, .. } = &span.ends[n] else { return 0.0 };
        let (Some(p), Some(o)) = (planned.get(other), spans.get(*other)) else { return 0.0 };
        let foot = Footprint::new(o, &p.summary);
        let half = (edges[1] - edges[0]) / 2.0;
        let mut d = 0.0;
        while d < length / 2.0 {
            let s = if n == 0 { s0 + d } else { s1 - d };
            let g = geodesy::from_ecef(line.at(s).0);
            if !foot.contains(g.lat.to_degrees(), g.lon.to_degrees(), half) {
                break;
            }
            d += 1.0;
        }
        d
    };
    let overlaps = [overlap(0), overlap(1)];
    let under = |d: f64| -> f64 {
        let from_end = |o: f64, d: f64| if o <= 0.0 { 0.0 } else { (1.0 - (d - o).max(0.0) / girder::EASE).clamp(0.0, 1.0) };
        UNDER * from_end(overlaps[0], d).max(from_end(overlaps[1], length - d))
    };
    let planned_ends: [Sourced<f64>; 2] = [0, 1].map(|n| {
        let mut end = ends[n].clone();
        if overlaps[n] > 0.0 {
            end.value -= UNDER;
            end.source = format!("{}, less {UNDER} m where the two overlap", end.source);
        }
        end
    });

    // Heights on the axis, in the deck's own stations from s0.
    let samples = (length / step).ceil().max(1.0) as usize;
    let even_step = length / samples as f64;
    let chord = |d: f64| ends[0].value + (ends[1].value - ends[0].value) * d / length;
    let raw_height = |d: f64| -> f64 {
        if surveyed {
            let points = &span.surveyed;
            let s = d + s0;
            let n = points.partition_point(|p| p[0] <= s);
            if n > 0 && n < points.len() {
                let (a, b) = (points[n - 1], points[n]);
                return a[1] + (b[1] - a[1]) * (s - a[0]) / (b[0] - a[0]).max(1e-9);
            }
            // Beyond the survey: down from its ends at the grade, to
            // where the deck meets its road.
        }
        chord(d).max(tent(&needs, step, grade_limit, d + s0))
    };
    // Under the deck it leaves, but never below what the clearances ask.
    let height_at = |d: f64| -> f64 { (raw_height(d) - under(d)).max(tent(&rule_needs, step, grade_limit, d + s0)) };
    let profile: Vec<f64> = (0..=samples).map(|k| height_at(k as f64 * even_step)).collect();

    // Where the deck is carried on over its road only because the
    // terrain has smoothed the embankment away, no higher than
    // `FILL_HIGHEST` over the drawn ground and over nothing that passes
    // under, it runs on fill: the structure, its piers and abutments are
    // the mapped bridge's.
    let fills: Vec<[f64; 2]> = [0usize, 1]
        .iter()
        .filter_map(|&n| {
            let (a, b) = if n == 0 { (0.0, m0 - s0) } else { (m1 - s0, length) };
            if b - a < 1.0 || rule_needs.iter().any(|q| q.at - q.reach - s0 < b && q.at + q.reach - s0 > a) {
                return None;
            }
            let k = (b - a).ceil() as usize;
            let highest = (0..=k).map(|i| a + (b - a) * i as f64 / k as f64).map(|d| height_at(d) - ground(d + s0)).fold(f64::MIN, f64::max);
            (highest <= FILL_HIGHEST).then_some([a, b])
        })
        .collect();
    let structure = [
        fills.iter().find(|f| f[0] == 0.0).map_or(0.0, |f| f[1]),
        fills.iter().find(|f| f[1] == length).map_or(length, |f| f[0]),
    ];
    let (stations, cuts, longest, _, _, count_source) = layout([s0 + structure[0], s0 + structure[1]]);
    let stations: Vec<f64> = stations.iter().map(|p| p + structure[0]).collect();
    let cleared: Vec<Cleared> = asked
        .iter()
        .filter(|(n, _, _)| (s0..=s1).contains(&span.crossings[*n].station))
        .map(|(n, under, clear)| {
            let c = &span.crossings[*n];
            // The deck is straight between its sections: the lower of
            // those either side of the crossing's reach.
            let low = [c.station - c.reach, c.station, c.station + c.reach]
                .iter()
                .map(|&s| {
                    let k = ((s - s0) / even_step).clamp(0.0, samples as f64);
                    let n = (k.floor() as usize).min(samples - 1);
                    profile[n] + (profile[n + 1] - profile[n]) * (k - n as f64)
                })
                .fold(f64::INFINITY, f64::min);
            Cleared { station: c.station, way: c.way, what: c.what.clone(), under: *under, soffit: low - run_at(c.station).map_or(depth.value, |run| run.section.depth), clearance: clear.clone() }
        })
        .collect();
    // The steepest grade over 5 m or the whole deck, if shorter.
    let reach = 5.0f64.min(length);
    let grade = (0..=samples)
        .map(|k| {
            let d = (k as f64 * even_step).min(length - reach);
            (height_at(d + reach) - height_at(d)).abs() / reach
        })
        .fold(0.0, f64::max);

    // Crossfall: 2 % down each side, or what meets the ground of a way
    // to one side at the ends.
    let crossfall_at = |end: usize| -> [f64; 2] {
        let mut fall = [-0.02, -0.02];
        let mut far = [0.0f64, 0.0f64];
        for (_, way) in &ways {
            if way.offset.abs() < 1.0 {
                continue;
            }
            let side = if way.offset < 0.0 { 0 } else { 1 };
            if way.offset.abs() > far[side] {
                far[side] = way.offset.abs();
                let slope = (way.ground[end] - mapped_ends[end].0.value) / way.offset.abs();
                fall[side] = slope.clamp(-0.04, 0.04);
            }
        }
        fall
    };
    let falls = [crossfall_at(0), crossfall_at(1)];
    let basis = if span.profile_source.is_some() { bridge::Basis::Interpolated } else if surveyed { bridge::Basis::Surveyed } else { bridge::Basis::Rule };

    // The description: sections evenly spaced (`Bridge::frame` takes
    // them so), and two of road each side.
    let approach = 2i64;
    let mut sections = Vec::new();
    for k in -approach..=(samples as i64 + approach) {
        let d = k as f64 * even_step;
        let on = (-1e-6..=length + 1e-6).contains(&d);
        let h = if d < 0.0 { planned_ends[0].value } else if d > length { planned_ends[1].value } else { height_at(d.clamp(0.0, length)) };
        let t = (d / length).clamp(0.0, 1.0);
        let fall = [falls[0][0] + (falls[1][0] - falls[0][0]) * t, falls[0][1] + (falls[1][1] - falls[0][1]) * t];
        sections.push(Section {
            station: d,
            position: point(d + s0, h).to_array(),
            edges: on.then(|| run_at(d + s0).map_or(edges, |run| [-run.section.width / 2., run.section.width / 2.])),
            crossfall: on.then_some(fall),
            beside: on.then_some(Beside { height: ground(d.clamp(0.0, length) + s0), water: 0.0 }),
            basis: if on { basis } else { bridge::Basis::Ground },
            uncertainty: 0.0,
        });
    }
    let bridge_ways: Vec<bridge::Way> = ways
        .iter()
        .map(|(d, w)| bridge::Way {
            id: w.id,
            highway: w.tags.get("highway").or(w.tags.get("railway")).cloned().unwrap_or_default(),
            lanes: Some(d.lanes as u32),
            direction: if d.one_way { w.direction } else { 0 },
            // The way runs on over the deck where the deck is carried on
            // over the road beyond it.
            stations: [if w.stations[0] <= m0 + 0.5 { 0.0 } else { w.stations[0] - s0 }, if w.stations[1] >= m1 - 0.5 { length } else { w.stations[1] - s0 }],
            offset: w.offset,
        })
        .collect();
    let description = Bridge {
        format: bridge::FORMAT,
        name: if span.name.is_empty() { format!("bridge of way {}", span.id) } else { span.name.clone() },
        attribution: spans.attribution.clone(),
        sources: Sources {
            osm: OsmSource { snapshot: spans.snapshot.clone(), ways: span.ways.iter().map(|w| w.id).chain(span.approaches.iter().flatten().copied()).collect() },
            lidar: LidarSource { survey: if surveyed && span.profile_source.is_none() { spans.survey.clone().unwrap_or_default() } else { String::new() }, crs: String::new(), returns: 0 },
        },
        length,
        step: even_step,
        sections,
        unsurveyed: if surveyed { Vec::new() } else { vec![[0.0, length]] },
        piers: Vec::new(),
        poles: Vec::new(),
        barriers: Vec::new(),
        markings: Vec::new(),
        ways: bridge_ways.clone(),
        inventory: span.inventory.as_ref().map(|m| m.record.clone()),
    };

    // Barriers: at the edges of the structure from where the deck has
    // left any it leaves in the air, and between carriageways going
    // opposite ways.
    let railed = [structure[0].max(overlaps[0]).min(structure[1] - 0.5), structure[1].min(length - overlaps[1]).max(structure[0] + 0.5)];
    let mut barriers = Vec::new();
    let edge_barrier = |offset: f64| -> Barrier {
        if paths_only {
            Barrier {
                line: vec![[railed[0], offset], [railed[1], offset]],
                height: 42.0 * 0.0254,
                foot: RAILING_FOOT,
                top: 0.08,
                material: Material::GalvanizedSteel,
                basis: Basis::Rule,
                source: "a pedestrian railing of 42 in (AASHTO LRFD 13.8.1) at the deck's edge".into(),
            }
        } else {
            Barrier {
                line: vec![[railed[0], offset], [railed[1], offset]],
                height: 0.81,
                foot: BARRIER_FOOT,
                top: 0.15,
                material: Material::Concrete,
                basis: Basis::Rule,
                source: "the 32 in safety-shape barrier (AASHTO Roadside Design Guide) at the deck's edge".into(),
            }
        }
    };
    barriers.push(edge_barrier(edges[0] + if paths_only { RAILING_FOOT } else { BARRIER_FOOT } / 2.0));
    let mut roads: Vec<(f64, f64, i8)> = ways.iter().filter(|(d, _)| !matches!(d.class, Class::Footway | Class::Cycleway | Class::Path)).map(|(d, w)| (w.offset, d.width, if d.one_way { w.direction } else { 0 })).collect();
    roads.sort_by(|a, b| a.0.total_cmp(&b.0));
    roads.dedup_by(|b, a| (a.0 - b.0).abs() < 1.0);
    for pair in roads.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a.2 != 0 && b.2 != 0 && a.2 != b.2 {
            let gap = (b.0 - b.1 / 2.0) - (a.0 + a.1 / 2.0);
            let middle = (a.0 + a.1 / 2.0 + b.0 - b.1 / 2.0) / 2.0;
            let mut median = edge_barrier(middle);
            median.source = format!("between carriageways going opposite ways, {gap:.1} m apart: the 32 in safety-shape barrier (AASHTO Roadside Design Guide)");
            barriers.push(median);
        }
    }
    barriers.push(edge_barrier(edges[1] - if paths_only { RAILING_FOOT } else { BARRIER_FOOT } / 2.0));
    // Edge rails follow the section at a change of deck width. Retain
    // the last station on the old section and the first on the new one.
    if !span.girder_runs.is_empty() {
        let last = barriers.len() - 1;
        for (i, side) in [(0, 0), (last, 1)] {
            let edge = &mut barriers[i];
            let sign = if side == 0 { 1. } else { -1. };
            let mut stations = vec![railed[0], railed[1]];
            for pair in span.girder_runs.windows(2).filter(|p| p[0].section.width != p[1].section.width) {
                let k = ((pair[0].stations[1] - s0) / even_step).floor();
                stations.extend([k * even_step, (k + 1.) * even_step]);
            }
            stations.sort_by(f64::total_cmp);
            edge.line = stations.into_iter().filter(|s| railed[0] <= *s && *s <= railed[1]).map(|s| {
                let width = run_at(s + s0).unwrap().section.width;
                [s, sign * (edge.foot - width) / 2.]
            }).collect();
        }
    }
    let strips = girder::strips(&description, &barriers, |id| {
        span.ways.iter().any(|w| w.id == id && w.tags.get("surface").is_some_and(|v| matches!(v.as_str(), "concrete" | "concrete:plates" | "concrete:lanes")))
    });

    // Paint: the ways' lines, where the ground has them.
    let mut markings = Vec::new();
    for ((d, w), on) in ways.iter().zip(&bridge_ways) {
        let sign = if w.direction >= 0 { 1.0 } else { -1.0 };
        for l in rules::lines(d) {
            let (paint, why) = match l.colour {
                Colour::White => (Paint::White, "white"),
                Colour::Yellow => (Paint::Yellow, "yellow"),
                Colour::Rail => (Paint::Rail, "a rail's head"),
            };
            markings.push(Marking {
                offset: w.offset + sign * l.offset,
                width: 2.0 * l.half_width,
                dashes: l.dashes.map(|(stripe, cycle)| [cycle, stripe, if sign > 0.0 { on.stations[0] } else { on.stations[1] }]),
                paint,
                basis: Basis::Rule,
                source: format!("road::rules::lines for way {}: {why}, as the ground has it", w.id),
            });
        }
    }
    markings.sort_by(|a, b| a.offset.total_cmp(&b.offset));
    markings.truncate(16);

    // A slab (the inventory's design 01) is the whole width deep: no body
    // under cantilevers.
    let overhang = if span.floor.is_some() || is_slab(span) { 0.0 } else { ((edges[1] - edges[0]) / 8.0).min(2.5) };
    let shape = Shape { overhang, edge: 0.3, root: 0.45 };
    let piers: Vec<Pier> = stations
        .iter()
        .enumerate()
        .map(|(n, &station)| {
            let span_beside = (cuts[n + 1] - cuts[n]).max(cuts[n + 2] - cuts[n + 1]);
            // At the joint choose the larger bent from its two adjacent
            // sections. Both road directions then carry the same portal.
            let run = span.girder_runs.iter().filter(|r| {
                r.stations[0] - 0.01 <= station + s0 && station + s0 <= r.stations[1] + 0.01
            }).max_by(|a,b| a.section.column_width.total_cmp(&b.section.column_width)
                .then(a.section.steel_columns.cmp(&b.section.steel_columns)));
            Pier {
                cap_depth: run.map(|r| r.section.cap_depth),
                cap_across: run.and_then(|r| r.section.cap_across),
                steel_column: run.is_some_and(|r| r.section.steel_columns),
                station,
                basis: if run.is_some() { Basis::Inventory } else { Basis::Rule },
                source: count_source.source.clone(),
                footing: run.and_then(|r| r.section.pedestal).map(|[width, top]| Footing {
                    along: [station - width / 2., station + width / 2.],
                    across: [-width / 2., width / 2.],
                    top,
                    basis: Basis::Inventory,
                }),
                columns: run.map_or_else(|| if edges[1] - edges[0] - 2.0 * shape.overhang >= 8.0 { 2 } else { 1 }, |r| r.section.columns),
                diameter: run.map_or((span_beside / 18.0).clamp(if paths_only { 0.5 } else { 0.9 }, 3.5), |r| r.section.column_width),
                bottom: ground(station + s0) - girder::EMBED,
            }
        })
        .collect();
    let units = if span.girder_runs.is_empty() {
        vec![Unit { box_width: None, stations: structure, material, longest_span: longest, depth: depth.clone() }]
    } else {
        span.girder_runs.iter().map(|r| Unit {
            box_width: r.section.box_width,
            stations: r.stations.map(|s| (s - s0).clamp(structure[0], structure[1])),
            material: if r.section.steel { Material::PaintedSteel } else { Material::Concrete },
            longest_span: (r.stations[1] - r.stations[0]) / f64::from(r.bays),
            depth: sourced(r.section.depth, Basis::Inventory, "published section"),
        }).collect()
    };
    let plan = Plan {
        format: girder::FORMAT,
        name: description.name.clone(),
        attribution: spans.attribution.clone(),
        piers,
        units,
        shape: sourced(shape, Basis::Rule, if is_slab(span) { "the inventory's design: a slab, as deep all across" } else { "chosen: a slab on a body narrower by an eighth of the width each side, at most 2.5 m" }),
        barriers,
        strips,
        markings,
        poles: span.lamp_posts.iter().cloned().map(|mut p| { p.station -= s0; p }).collect(),
        pole_shape: sourced(girder::PoleShape { foot: 0.25, top: 0.14, arm: 0.1, lamp: [0.7, 0.3, 0.12] }, Basis::Rule, if span.lamp_posts.is_empty() { "no poles" } else { "typical tapered lighting standard and tubular arm" }),
        abutments: [ground(s0 + structure[0]) - girder::EMBED, ground(s0 + structure[1]) - girder::EMBED],
        fills: fills
            .iter()
            .map(|&stations| girder::Fill {
                stations,
                slope: sourced(FILL_SLOPE, Basis::Rule, "Caltrans Highway Design Manual, index 304.1: fill slopes 1:2 at the steepest; an embankment the 10 m terrain has smoothed away"),
            })
            .collect(),
        ends: planned_ends.clone(),
    };
    let unmade = span
        .structure
        .as_ref()
        .filter(|s| matches!(s.as_str(), "suspension" | "simple-suspension" | "cable-stayed" | "arch" | "truss" | "movable" | "floating"))
        .map(|s| format!("the map's bridge:structure={s}"))
        .or_else(|| {
            span.inventory.as_ref().map(|m| &m.record.main).filter(|m| matches!(m.design_code.as_str(), "09" | "10" | "11" | "12" | "13" | "14" | "15" | "16" | "17")).map(|m| format!("the inventory's design: {}", m.design))
        });
    let summary = Summary {
        id: span.id,
        name: span.name.clone(),
        carries: first.class.name().to_string(),
        length,
        deck: extent,
        edges,
        width,
        spans: sourced(stations.len() as u32 + 1, count_source.basis, count_source.source.clone()),
        piers: stations,
        depth,
        profile_source: span.profile_source.clone(),
        heights: if span.profile_source.is_some() { Basis::Inventory } else if surveyed { Basis::Measured } else { Basis::Rule },
        ends: {
            let eased = girder::eased(&description, &plan);
            [[eased.height(0.0), planned_ends[0].value], [eased.height(length), planned_ends[1].value]]
        },
        grade,
        fills: fills.clone(),
        surveyed_off: surveyed.then(|| {
            // The rules' heights: the chord between the mapped ends,
            // raised over what passes under.
            let (e0, e1) = (mapped_ends[0].0.value, mapped_ends[1].0.value);
            let offs: Vec<f64> = span
                .surveyed
                .iter()
                .map(|p| {
                    let rule = (e0 + (e1 - e0) * (p[0] - m0) / (m1 - m0)).max(tent(&rule_needs, step, grade_limit, p[0]));
                    (p[1] - rule).abs()
                })
                .collect();
            [offs.iter().sum::<f64>() / offs.len().max(1) as f64, offs.iter().copied().fold(0.0, f64::max)]
        }),
        crossings: cleared,
        inventory: span.inventory.as_ref().map(|m| m.record.structure_number.trim().to_string()),
        unmade: unmade.filter(|_| span.truss_range.is_none()),
    };
    Ok(Planned { bridge: description, plan, summary })
}
