//! A bridge of the map made into a girder bridge: from a deck as the
//! map, the terrain, the inventory and perhaps lidar have it
//! (`crate::span`), the description `crate::girder` makes a shape of,
//! and the plan with every number that description leaves open.
//!
//! `plan(spans, span, planned, terrain)` is a pure function of the decks,
//! those planned before and the terrain as cut; the build runs it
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
//! | Where the deck begins and ends | the mapped bridge; an end on the ground moves out to the other carriageway's end where the inventory has both as one structure (item 8), by `PAIR_SHIFT` at most | the map; the inventory |
//! | The road's profile | one profile along the whole axis, approaches and deck: at or above what the crossings ask, on the lidar's or the published deck where there is one, on the ground at the deck's ends and at the axis's ends, no steeper than the class's grade, with parabolic vertical curves (`crate::grade`); beyond `NEAR_GROUND` of the deck, never under the ground, at the ground's own grade; where it would not come down to the ground before the axis's end, its height over the ground falls by the class's grade at least, out from the deck, so that it comes down a hill steeper than the rule with the hill. Where these disagree, the ground at the axis's ends gives way first, then the survey's slack; a crossing's clearance never does | Caltrans Highway Design Manual, table 204.3 and index 204.4 |
//! | Height at the ends | the profile's there; at a joint in the air, the other deck's roadway and grade carried on for `JOINT_LOOK` | the profile; the other deck |
//! | Where two decks wait on each other | the height both decks' clearances ask of the joint, never the ground's | chosen |
//! | The ground beside the approaches | shaped to the road's profile at build time (`crate::embankment`); the rest of the approach, the roads that join it and the roads beside the deck on their ground keep their ground | Caltrans Highway Design Manual, index 304.1 |
//! | Walled ramp | where a road on its ground within a cell of the terrain's lattice keeps ground more than `TOLERANCE` under the raised approach, or a path's axis ends in the air: the approach's own road on its profile, past the axis's end at its grade or 1:12 for a path, to the ground or a cell past the last such road, with upright retaining walls and no parapet (`ramps`) | chosen; 2010 ADA Standards for Accessible Design, 405.2 |
//! | Where a crossing passes under within a cell of a ground end | the deck carried on past it, by its reach and two cells of the terrain's lattice (`beyond_crossings`) | chosen: the end meets the ground clear of what it spans |
//! | Clearance over a freeway, an expressway, a ramp or a primary road | 16.5 ft in California, 16 ft elsewhere | Caltrans Highway Design Manual, index 309.2; AASHTO Green Book, as FHWA-SA-07-011 gives it |
//! | Clearance over other roads | 15 ft in California, 14 ft elsewhere | the same |
//! | Clearance over a railway | 22.5 ft in California, 23 ft elsewhere | California PUC General Order 26-D; AREMA Manual for Railway Engineering, chapter 28 |
//! | Clearance over a path | 10 ft | AASHTO Guide for the Development of Bicycle Facilities, 2012, 5.2.5 |
//! | Clearance over water | 1 m over a river or canal, 0.5 m over a stream, a drain or a ditch, above the terrain's surface there | chosen |
//! | Clearance where the inventory has one | item 54B, over the road or railway item 54A says | the inventory |
//! | How many spans | the inventory's (items 45 and 46) where its structure is as long as the deck; where it is not, its mean span (items 45, 46 and 49), held to between half and all of its longest span (item 48), over the deck's length; without a record, one for each 30 m of a girder deck, 12 m of a slab's, a railway's 25 m | chosen |
//! | Where the piers are | equally spaced, then each moved out of what passes under, to the nearer side of it and a metre on, and dropped where that leaves two closer than 3 m | chosen |
//! | Depth of the girders | AASHTO's share of the longest span, no longer than the inventory's (item 48), by the inventory's material and design, main spans and approach spans (items 43 and 44), the deeper of the two; without, as prestressed concrete girders of simple spans. Under a surveyed roadway, no deeper than the room over the clearance below, 0.3 m at least | AASHTO LRFD table 2.5.2.6.3-1; National Bridge Inventory, items 43 to 49 and 54B |
//! | Crossfall | 2 % down from the axis each side; where a second carriageway or a path is on the deck, what makes it meet its own ground at the ends, at most 4 % | AASHTO Green Book, 1.5 to 2 %; the meeting is chosen |
//! | Barriers | at both edges the 32 in safety shape; between carriageways going opposite ways, one more; on a footway's or cycleway's deck a railing of 42 in | AASHTO Roadside Design Guide; AASHTO LRFD 13.8.1 |
//! | The roadway's surface | as the map tags the roads on the ground at its ends, concrete only where each tagged end is; where neither end is tagged, the deck's own tag (`concrete_road`) | the map |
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
use crate::grade;
use crate::girder::{self, Barrier, Basis, Footing, Marking, Material, Paint, Pier, Plan, Shape, Sourced, Unit, Walled, sourced};
use crate::span::{End, Span, Spans, Under};

const FOOT: f64 = 0.3048;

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
/// The safety-shape barrier's height, m: 32 in, AASHTO Roadside Design
/// Guide.
const BARRIER: f64 = 0.81;
/// A pedestrian railing's height, m: 42 in, AASHTO LRFD Bridge Design
/// Specifications, 13.8.1.
const RAILING: f64 = 42.0 * 0.0254;
/// The steepest running slope of a ramp people walk on: 1:12, 2010 ADA
/// Standards for Accessible Design, 405.2.
const ADA_RAMP: f64 = 1.0 / 12.0;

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
    /// How far a walled ramp carries the road on beyond each end of the
    /// deck, m, along the axis (`ramps`).
    #[serde(default)]
    pub ramps: [f64; 2],
    /// A walled ramp's edges, its walls' outer faces, offsets from the
    /// axis, m.
    #[serde(default)]
    pub ramp_edges: [f64; 2],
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
    /// The roads beside it the terrain is shaped to.
    pub grading: Vec<Corridor>,
    /// The edges of the road the deck's ends meet on the ground,
    /// offsets from the axis, m: the axis's way alone.
    pub approach: [f64; 2],
    /// Whether each end of the deck meets the road on the ground.
    pub ground_ends: [bool; 2],
    /// The road's profile along the whole axis, every `Span::length`
    /// over `road.len() - 1` metres, above the ellipsoid, m.
    pub road: Vec<f64>,
    /// The grade a walled ramp comes down at past the axis's end.
    pub descent: f64,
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

    /// The station of the point of the line nearest a point, and how far
    /// it is from it, m.
    fn locate(&self, point: DVec3) -> (f64, f64) {
        let mut best = (0.0, f64::INFINITY);
        for n in 0..self.feet.len().saturating_sub(1) {
            let (a, b) = (self.feet[n], self.feet[n + 1]);
            let ab = b - a;
            let t = ((point - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
            let d = point.distance(a + ab * t);
            if d < best.1 {
                best = (self.stations[n] + t * (self.stations[n + 1] - self.stations[n]), d);
            }
        }
        best
    }
}

/// How far apart the axes of one structure's carriageways may be, m:
/// chosen, wider than a freeway's two carriageways and median.
const PAIR_REACH: f64 = 60.0;

/// How far a deck's end on the ground moves out to its pair's at most,
/// m: chosen; further apart, the map's ends are taken as the
/// structure's.
const PAIR_SHIFT: f64 = 60.0;

/// How much of its axis a deck's end moved out to its pair's leaves
/// beyond it at least, m: chosen, room for the road on the ground to
/// come up to the deck. Where less is left, the map's end is taken.
const PAIR_ROOM: f64 = 20.0;

/// The deck's extent on its axis: the mapped bridge, with each end on
/// the ground moved out to the abutment line of the other carriageway
/// of the same structure (the inventory's item 8), where that end is
/// further out and its axis runs on `PAIR_ROOM` beyond. The other's
/// ends are where its deck ends, carried past what it crosses
/// (`beyond_crossings`). The two carriageways then begin and end
/// together.
fn paired_extent(spans: &Spans, span: &Span, line: &Line) -> [f64; 2] {
    let mut extent = span.mapped;
    let Some(mine) = span.inventory.as_ref().map(|m| m.record.structure_number.trim()).filter(|s| !s.is_empty()) else { return extent };
    for other in spans.spans.iter().filter(|o| o.id != span.id && o.inventory.as_ref().is_some_and(|m| m.record.structure_number.trim() == mine)) {
        let theirs = Line::new(&other.axis);
        for station in beyond_crossings(other, other.mapped) {
            let (s, distance) = line.locate(theirs.at(station).0);
            if distance > PAIR_REACH {
                continue;
            }
            if matches!(span.ends[0], End::Ground { .. }) && s < extent[0] && span.mapped[0] - s <= PAIR_SHIFT && s >= PAIR_ROOM {
                extent[0] = s;
            }
            if matches!(span.ends[1], End::Ground { .. }) && s > extent[1] && s - span.mapped[1] <= PAIR_SHIFT && s <= span.length - PAIR_ROOM {
                extent[1] = s;
            }
        }
    }
    extent
}

/// A deck's extent carried past what crosses under it at a ground end:
/// a bridge's abutment stands beyond the road, railway or water it
/// spans, so a crossing within `LATTICE` of the end is spanned with two
/// cells of the terrain to spare, for the end to meet the ground clear
/// of it. The axis runs on `PAIR_ROOM` beyond.
fn beyond_crossings(span: &Span, mut extent: [f64; 2]) -> [f64; 2] {
    loop {
        let before = extent;
        for c in span.crossings.iter().filter(|c| matches!(c.under, Under::Ground { .. })) {
            if matches!(span.ends[0], End::Ground { .. }) && c.station - c.reach < extent[0] + LATTICE && c.station + c.reach > extent[0] - LATTICE {
                extent[0] = extent[0].min(c.station - c.reach - 2.0 * LATTICE).max(PAIR_ROOM.min(extent[0]));
            }
            if matches!(span.ends[1], End::Ground { .. }) && c.station + c.reach > extent[1] - LATTICE && c.station - c.reach < extent[1] + LATTICE {
                extent[1] = extent[1].max(c.station + c.reach + 2.0 * LATTICE).min((span.length - PAIR_ROOM).max(extent[1]));
            }
        }
        if extent == before {
            return extent;
        }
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

/// The decks a deck is planned after: those it ends on or passes over.
/// With `reads`, also those that each deck it ends on passes over, which
/// the height of a joint both decks wait on reads (`joint_need`): every
/// deck its plan reads.
fn needs(spans: &Spans, index: &HashMap<i64, usize>, n: usize, reads: bool) -> Vec<usize> {
    let under = |s: &Span| -> Vec<usize> {
        s.crossings
            .iter()
            .filter_map(|c| match c.under {
                Under::Deck { span, .. } => index.get(&span).copied(),
                _ => None,
            })
            .collect()
    };
    let s = &spans.spans[n];
    let ends: Vec<usize> = s
        .ends
        .iter()
        .filter_map(|e| match e {
            End::Deck { span, .. } => index.get(span).copied(),
            _ => None,
        })
        .collect();
    let second: Vec<usize> = if reads { ends.iter().flat_map(|&m| under(&spans.spans[m])).collect() } else { Vec::new() };
    let mut out: Vec<usize> = ends.iter().copied().chain(under(s)).filter(|&m| m != n).collect();
    for m in second {
        if m != n && !out.contains(&m) {
            out.push(m);
        }
    }
    out
}

/// The order to plan decks in: each after those it ends on or passes
/// over. Where two decks would wait on each other, one goes first and
/// the other meets the terrain instead.
fn order(spans: &Spans, needs: &[Vec<usize>]) -> Vec<usize> {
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
            for &m in &needs[n] {
                if state[m] == 0 {
                    stack.push((m, false));
                }
            }
        }
    }
    out
}

/// The decks in waves to plan them in, each wave's decks apart from one
/// another, so that a wave is planned on every core: each deck after
/// the decks it reads that come before it in `order`, and before those
/// that come after, which it plans without. Each deck then reads what
/// it would in `order` one at a time.
pub fn waves(spans: &Spans) -> Vec<Vec<usize>> {
    let index: HashMap<i64, usize> = spans.spans.iter().enumerate().map(|(n, s)| (s.id, n)).collect();
    let after: Vec<Vec<usize>> = (0..spans.spans.len()).map(|n| needs(spans, &index, n, false)).collect();
    let order = order(spans, &after);
    let needs: Vec<Vec<usize>> = (0..spans.spans.len()).map(|n| needs(spans, &index, n, true)).collect();
    let mut wave: Vec<Option<usize>> = vec![None; spans.spans.len()];
    // The earliest wave each deck may be in: after every deck before it
    // that plans without it.
    let mut floor = vec![0usize; spans.spans.len()];
    for &n in &order {
        let w = needs[n].iter().filter_map(|&m| wave[m].map(|w| w + 1)).fold(floor[n], usize::max);
        wave[n] = Some(w);
        for &m in needs[n].iter().filter(|&&m| wave[m].is_none()) {
            floor[m] = floor[m].max(w + 1);
        }
    }
    let mut out: Vec<Vec<usize>> = Vec::new();
    for &n in &order {
        let w = wave[n].expect("every deck has its wave");
        if out.len() <= w {
            out.resize(w + 1, Vec::new());
        }
        out[w].push(n);
    }
    out
}

/// The share of the longest span the girders are deep, by the
/// inventory's codes, or AASHTO's row for prestressed girders of simple
/// spans. A structure of main and approach spans of other kinds is as
/// deep as the deeper of the two: one depth is drawn for the deck.
fn depth_of(span: &Span, longest: f64) -> (Sourced<f64>, Material) {
    // The girders are as deep as the structure's longest span asks, item
    // 48, where a pier moved clear of a crossing makes a longer one.
    let longest = match span.inventory.as_ref().map(|m| m.record.max_span) {
        Some(most) if most > 0.0 => longest.min(most),
        _ => longest,
    };
    let structure = span.inventory.as_ref().map(|m| &m.record.main);
    let (ratio, what) = structure.map_or(girder::depth_ratio("", ""), |s| girder::depth_ratio(&s.material_code, &s.design_code));
    let material = match structure.map(|s| s.material_code.as_str()) {
        Some("3" | "4") => Material::PaintedSteel,
        _ => Material::Concrete,
    };
    let basis = if structure.is_some() { Basis::Inventory } else { Basis::Rule };
    let mut depth = ratio * longest;
    let mut source = format!("AASHTO LRFD Bridge Design Specifications, table 2.5.2.6.3-1: {what}, here {longest:.1} m");
    // The approach spans (items 44, 46): their mean length, as long as
    // the main spans leave them (items 45, 48, 49), no longer than the
    // longest.
    if let Some(m) = &span.inventory
        && let Some(approach) = &m.record.approach
        && m.record.approach_spans > 0
    {
        let left = m.record.structure_length - f64::from(m.record.main_spans) * m.record.max_span;
        let each = (left / f64::from(m.record.approach_spans)).clamp(0.0, longest);
        let (ratio, what) = girder::depth_ratio(&approach.material_code, &approach.design_code);
        if ratio * each > depth {
            depth = ratio * each;
            source = format!("AASHTO LRFD Bridge Design Specifications, table 2.5.2.6.3-1: the approach spans, {what}, here {each:.1} m, items 44, 45, 46, 48 and 49");
        }
    }
    // Not under a slab's 0.3 m, whatever the span.
    (sourced(depth.max(0.3), basis, source), material)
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
    // Each pier, and whether it was moved from its place.
    let mut out: Vec<(f64, bool)> = Vec::new();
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
        if at > CLOSEST && at < length - CLOSEST && out.iter().all(|&(o, _)| (o - at).abs() >= CLOSEST) {
            out.push((at, at != ideal));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    // A moved pier no nearer than half a span to the next pier or an
    // end: where it would be, it is dropped and the span is longer.
    let least = length / f64::from(count.max(1)) / 2.0;
    loop {
        // Gap n is between pier n - 1 and pier n, counted from 1; the
        // ends are 0 and out.len() + 1.
        let at = |n: usize| if n == 0 { 0.0 } else if n > out.len() { length } else { out[n - 1].0 };
        let moved = |n: usize| [n - 1, n].into_iter().find(|&m| m >= 1 && m <= out.len() && out[m - 1].1);
        let short = (1..=out.len() + 1).filter(|&n| at(n) - at(n - 1) < least && moved(n).is_some()).min_by(|&a, &b| (at(a) - at(a - 1)).total_cmp(&(at(b) - at(b - 1))));
        let Some(m) = short.and_then(moved) else { break };
        out.remove(m - 1);
    }
    out.into_iter().map(|(s, _)| s).collect()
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
/// not drawn under it where it carries that road (`paver`). Under a
/// walled ramp it is: the ramp's walls and roadway hide it, and the
/// pause menu's map and a road farther than the ramp is seen draw it.
pub struct Footprint {
    line: Line,
    deck: [f64; 2],
    edges: [f64; 2],
}

impl Footprint {
    pub fn new(span: &Span, summary: &Summary) -> Footprint {
        Footprint { line: Line::new(&span.axis), deck: summary.deck, edges: summary.edges }
    }

    /// Where a deck's walled ramps are in plan: its roadway carries the
    /// road there, not the ground.
    pub fn walled(span: &Span, summary: &Summary) -> Vec<Footprint> {
        let [from, to] = summary.deck;
        [[from - summary.ramps[0], from], [to, to + summary.ramps[1]]]
            .into_iter()
            .filter(|[a, b]| b - a > 1e-6)
            .map(|deck| Footprint { line: Line::new(&span.axis), deck, edges: summary.ramp_edges })
            .collect()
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

/// How far beyond a joint in the air the other deck's grade is read and
/// carried on into this one, m: chosen, a section and a half.
const JOINT_LOOK: f64 = 5.0;

/// The spacing of a road's profile along a deck's axis, m: chosen, half
/// the terrain samples' spacing.
const PROFILE_STEP: f64 = 2.5;

/// How far a surveyed deck may stand above its survey, m: chosen, the
/// survey's noise on a roadway, where a curve must clear a crossing.
const SURVEY_SLACK: f64 = 0.1;

/// What passes under a deck, and the clearance each asks for: the
/// crossing's index, the height of what passes under, and the clearance.
fn asked_clearances(spans: &Spans, span: &Span, planned: &HashMap<i64, Planned>, extent: [f64; 2], jurisdiction: Jurisdiction) -> Vec<(usize, f64, Sourced<f64>)> {
    let mut asked = Vec::new();
    for (n, c) in span.crossings.iter().enumerate() {
        // Off the deck the road is on the ground: what it crosses there
        // it meets at grade or passes under, and asks nothing of it.
        if c.station + c.reach < extent[0] || c.station - c.reach > extent[1] {
            continue;
        }
        let under = match &c.under {
            Under::Ground { height } => *height,
            Under::Deck { span: other, station } => match planned.get(other) {
                // Its station is on the mapped bridge's own line.
                Some(p) => girder::eased(&p.bridge, &p.plan).height(*station + spans.get(*other).map_or(0.0, |o| o.mapped[0]) - p.summary.deck[0] + p.summary.ramps[0]),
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
    asked
}

/// The heights a deck's crossings ask of its roadway, with the girders'
/// depth for spans of `typical` length: for a joint planned before the
/// deck's spans are.
fn clearance_needs(spans: &Spans, span: &Span, planned: &HashMap<i64, Planned>, jurisdiction: Jurisdiction) -> Vec<Need> {
    let (depth, _) = depth_of(span, 30.0);
    asked_clearances(spans, span, planned, span.mapped, jurisdiction)
        .into_iter()
        .map(|(n, under, clear)| Need { at: span.crossings[n].station, reach: span.crossings[n].reach, height: under + clear.value + depth.value })
        .collect()
}

/// The height a deck's crossings ask of its roadway at a station: each
/// crossing's, carried down at the design's grade with its crest curve.
fn joint_need(needs: &[Need], at: f64, step: f64, design: &grade::Design) -> f64 {
    let knee = design.grade / design.crest;
    let drop = |d: f64| if d <= knee { 0.5 * design.crest * d * d } else { 0.5 * design.crest * knee * knee + design.grade * (d - knee) };
    needs.iter().map(|n| n.height - drop(((at - n.at).abs() - n.reach - step).max(0.0))).fold(f64::NEG_INFINITY, f64::max)
}

/// A road on the ground beside a deck that the terrain is shaped to: an
/// approach, or a road that joins one (`crate::embankment`).
#[derive(Clone, Debug, PartialEq)]
pub struct Corridor {
    /// Latitude, longitude, degrees, and the roadway's height on the
    /// axis above the ellipsoid, m, from the deck's end or the junction
    /// outwards, every `PROFILE_STEP` or so.
    pub points: Vec<[f64; 3]>,
    /// The roadway's edges, offsets from the axis, m.
    pub edges: [f64; 2],
    /// Whether it starts at the deck's end, where the deck rests on it.
    pub at_deck: bool,
    /// The crossfall each side of the axis, as `girder::rise` takes it:
    /// the deck's at its end, so that the two meet across their width.
    pub fall: [f64; 2],
    /// Whether it is on its ground, not raised: the terrain under it
    /// stays as it is, and no other road's embankment buries it.
    pub ground: bool,
    /// The map's ways it follows. A road on its ground does not keep
    /// its ground where a raised corridor of one of its ways is: there
    /// another deck carries it up to its own end.
    pub ways: Vec<i64>,
}

/// How far beyond a deck's ends the ground holds its profile up at the
/// design's grades and curves, m: chosen, two profile steps, so that
/// a deck's ends stand on the ground and the ground further away,
/// which can climb more steeply than the rule, does not raise the deck.
const NEAR_GROUND: f64 = 2.0 * PROFILE_STEP;

/// The terrain's finest lattice the carve shapes, m: about the spacing
/// of level 13 (`crate::embankment::spacing`).
const LATTICE: f64 = 9.6;

/// How far a road must stand above its ground to be on an embankment,
/// m: chosen, a few centimetres, less than the terrain's quantum shows.
const RAISED: f64 = 0.03;

/// The crossfall of a road on the ground, each side of its crown: AASHTO
/// Green Book, 1.5 to 2 %.
const CROWN: f64 = 0.02;

/// The approaches beyond a deck's ends where its road stands above the
/// ground, and the roads that join them there, each with its profile
/// down to the ground (`crate::grade`). `terrain` is the ground at a
/// latitude and longitude.
#[allow(clippy::too_many_arguments)]
fn grading(span: &Span, line: &Line, road: &[f64], fine: f64, extent: [f64; 2], edges: [f64; 2], falls: [[f64; 2]; 2], terrain: &dyn Fn(f64, f64) -> Option<f64>, ground: &dyn Fn(f64) -> f64, jurisdiction: Jurisdiction) -> Vec<Corridor> {
    let road_at = |s: f64| {
        let k = ((s / fine).floor() as usize).min(road.len().saturating_sub(2));
        let t = ((s - k as f64 * fine) / fine).clamp(0.0, 1.0);
        road[k] + (road[(k + 1).min(road.len() - 1)] - road[k]) * t
    };
    let degrees = |p: DVec3| {
        let g = geodesy::from_ecef(p);
        [g.lat.to_degrees(), g.lon.to_degrees()]
    };
    let mut out = Vec::new();
    // Where each approach is raised, from the deck's end outwards.
    let mut raised = [extent[0], extent[1]];
    for n in 0..2 {
        let sign = if n == 0 { -1.0 } else { 1.0 };
        let mut points = Vec::new();
        let mut d = 0.0;
        loop {
            let s = extent[n] + sign * d;
            if !(0.0..=span.length).contains(&s) {
                break;
            }
            let h = road_at(s);
            if d > 0.0 && h - ground(s) < RAISED {
                break;
            }
            let [lat, lon] = degrees(line.at(s).0);
            points.push([lat, lon, h]);
            raised[n] = s;
            d += fine;
        }
        // The deck's own ways and those the axis follows beyond this end.
        let ways: Vec<i64> = span.ways.iter().map(|w| w.id).chain(span.approaches[n].iter().copied()).collect();
        if points.len() >= 2 {
            out.push(Corridor { points, edges, at_deck: true, fall: falls[n], ground: false, ways: ways.clone() });
        }
        // The rest of the approach is on its ground.
        let mut rest = Vec::new();
        let mut s = raised[n];
        while (0.0..=span.length).contains(&s) {
            let [lat, lon] = degrees(line.at(s).0);
            rest.push([lat, lon, ground(s)]);
            s += sign * fine;
        }
        if rest.len() >= 2 {
            out.push(Corridor { points: rest, edges, at_deck: false, fall: [-CROWN, -CROWN], ground: true, ways });
        }
    }
    // The other roads on the ground beside it keep their ground.
    for piece in span.beside.iter().filter(|b| b.axis.len() >= 2) {
        let points: Vec<[f64; 3]> = piece.axis.iter().map(|p| [p[0], p[1], terrain(p[0], p[1]).unwrap_or(0.0)]).collect();
        out.push(Corridor { points, edges: [-piece.width / 2.0, piece.width / 2.0], at_deck: false, fall: [-CROWN, -CROWN], ground: true, ways: vec![piece.way] });
    }
    // The roads that join a raised approach come down to the ground too.
    for branch in &span.branches {
        if branch.axis.len() < 2 || (extent[0]..=extent[1]).contains(&branch.station) {
            continue;
        }
        let on = (branch.station <= extent[0] + 1e-6 && branch.station >= raised[0] - 1e-6) || (branch.station >= extent[1] - 1e-6 && branch.station <= raised[1] + 1e-6);
        let start = road_at(branch.station);
        let bline = Line::new(&branch.axis);
        let length = *bline.stations.last().unwrap_or(&0.0);
        let count = ((length / PROFILE_STEP).ceil() as usize).max(1);
        let step = length / count as f64;
        let places: Vec<[f64; 2]> = (0..=count).map(|k| degrees(bline.at(k as f64 * step).0)).collect();
        let Some(heights): Option<Vec<f64>> = places.iter().map(|p| terrain(p[0], p[1])).collect() else { continue };
        let edges = [-branch.width / 2.0, branch.width / 2.0];
        let on_ground = |from: usize| -> Option<Corridor> {
            let points: Vec<[f64; 3]> = (from..=count).map(|k| [places[k][0], places[k][1], heights[k]]).collect();
            (points.len() >= 2).then_some(Corridor { points, edges, at_deck: false, fall: [-CROWN, -CROWN], ground: true, ways: vec![branch.way] })
        };
        if !(on && start - ground(branch.station) >= RAISED) {
            out.extend(on_ground(0));
            continue;
        }
        let Some(class) = road::class::CLASSES.iter().copied().find(|c| c.name() == branch.class) else { continue };
        let design = grade::design(class);
        // Down from the approach at the design's grade to the ground,
        // which holds it up only where it is, as on the approach.
        let mut lower = vec![f64::NEG_INFINITY; count + 1];
        let mut upper = vec![f64::INFINITY; count + 1];
        lower[0] = start;
        upper[0] = start;
        upper[count] = heights[count];
        let profile = grade::profile(step, &lower, &upper, &design);
        let mut points = Vec::new();
        for k in 0..=count {
            if k > 0 && profile[k].max(heights[k]) - heights[k] < RAISED {
                break;
            }
            points.push([places[k][0], places[k][1], profile[k]]);
        }
        let _ = jurisdiction;
        let last = points.len().saturating_sub(1);
        if points.len() >= 2 {
            out.push(Corridor { points, edges, at_deck: false, fall: [-CROWN, -CROWN], ground: false, ways: vec![branch.way] });
        }
        out.extend(on_ground(last));
    }
    out
}

/// How far a road may stand from the ground it meets or that a road
/// beside it keeps, m: chosen, the bump the road ground test allows
/// (`assets/terrain/road_ground_test.rs`).
pub const TOLERANCE: f64 = 0.5;

/// How far past the axis's end a walled ramp may come down, m: chosen,
/// a 1:12 ramp's run from 10 m up.
const PAST_AXIS: f64 = 120.0;

/// The walled ramps a planned deck needs beyond its ends, m along the
/// axis from each end; 0 where it needs none.
///
/// Out from each end the road keeps to its profile, on past the axis's
/// end at `Planned::descent` where it is still raised there, until it
/// is within `TOLERANCE` of the ground. The terrain's lattice cannot
/// hold that stretch as an embankment where a road on its ground within
/// a cell of it keeps ground more than `TOLERANCE` below it, or past the
/// axis's end, where the map has no road on. There a walled ramp
/// carries the road: to the ground past the axis's end, otherwise a
/// cell past the last such road, where the embankment takes it. `kept`
/// says whether the ground at a place is a road's own, not a raised
/// road's.
pub fn ramps(span: &Span, p: &Planned, terrain: &dyn Fn(f64, f64) -> Option<f64>, kept: &dyn Fn(f64, f64) -> bool) -> [f64; 2] {
    let line = Line::new(&span.axis);
    let samples = p.road.len().saturating_sub(1).max(1);
    let fine = span.length / samples as f64;
    let on_profile = |s: f64| -> f64 {
        if s < 0.0 {
            p.road[0] + p.descent * s
        } else if s > span.length {
            p.road[samples] - p.descent * (s - span.length)
        } else {
            let k = ((s / fine).floor() as usize).min(samples - 1);
            let t = ((s - k as f64 * fine) / fine).clamp(0.0, 1.0);
            p.road[k] + (p.road[k + 1] - p.road[k]) * t
        }
    };
    // The roads on their ground beside it or that join it, by piece,
    // and their half widths. A road that joins it meets it at grade:
    // its first cell and the road's width are not beside it.
    let half = p.approach[0].abs().max(p.approach[1].abs());
    let pieces: Vec<(DVec3, DVec3, f64)> = span
        .beside
        .iter()
        .map(|b| (b, 0.0))
        .chain(span.branches.iter().map(|b| (b, LATTICE + half + b.width / 2.0)))
        .flat_map(|(b, skip)| {
            let feet: Vec<DVec3> = b.axis.iter().map(|q| geodesy::to_ecef(Geodetic::from_degrees(q[0], q[1], 0.0))).collect();
            let start = feet.first().copied();
            feet.windows(2)
                .filter(move |w| start.is_none_or(|a| w[1].distance(a) > skip))
                .map(|w| (w[0], w[1], b.width / 2.0))
                .collect::<Vec<_>>()
        })
        .collect();
    let mut out = [0.0, 0.0];
    for n in 0..2 {
        let sign = if n == 0 { -1.0 } else { 1.0 };
        let from = p.summary.deck[n];
        let axis_end = if n == 0 { 0.0 } else { span.length };
        let ground_at = |s: f64| {
            let g = geodesy::from_ecef(line.at(s).0);
            terrain(g.lat.to_degrees(), g.lon.to_degrees())
        };
        // The road at the deck's end within tolerance of the ground: no
        // walled ramp.
        if ground_at(from).is_none_or(|g| on_profile(from) - g < TOLERANCE) {
            continue;
        }
        // Past the axis's end only for a path the map ends in the air:
        // a road ended so runs on to another deck or a junction the axis
        // does not follow.
        let path = matches!(p.summary.carries.as_str(), "footway" | "cycleway" | "path");
        let open = path && ground_at(axis_end).is_some_and(|g| on_profile(axis_end) - g >= TOLERANCE);
        let limit = (axis_end - from).abs() + if open { PAST_AXIS } else { 0.0 };
        // How far out the last conflict is, and whether the road runs
        // past the axis's end.
        let mut last: Option<f64> = None;
        let mut past = false;
        let mut d = fine;
        while d <= limit + 1e-6 {
            let s = from + sign * d;
            let h = on_profile(s);
            let (foot, _) = line.at(s);
            let Some(ground) = ground_at(s) else { break };
            if h - ground < TOLERANCE {
                // Landed: the ramp ends here past the axis, or a cell past
                // the last conflict, where the terrain holds the road.
                if past {
                    out[n] = d;
                } else if let Some(c) = last {
                    out[n] = (c + LATTICE).min(d);
                }
                break;
            }
            if !(0.0..=span.length).contains(&s) {
                past = true;
            }
            for &(a, b, w) in &pieces {
                let ab = b - a;
                let t = ((foot - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
                let q = a + ab * t;
                // Within a cell of its edge; one that crosses or merges
                // with it meets it at grade.
                let gap = q.distance(foot) - w - half;
                if !(0.0..LATTICE).contains(&gap) {
                    continue;
                }
                // What passes under the deck itself meets its abutment,
                // not the ramp.
                if sign * (line.locate(q).0 - from) < 0.0 {
                    continue;
                }
                let gq = geodesy::from_ecef(q);
                let (lat, lon) = (gq.lat.to_degrees(), gq.lon.to_degrees());
                if kept(lat, lon) && terrain(lat, lon).is_some_and(|kept| h - kept > TOLERANCE) {
                    last = Some(d);
                    break;
                }
            }
            d += fine;
        }
        // Still raised where the walk ends: a cell past the last conflict
        // on the axis, none past its end.
        if out[n] == 0.0 && let Some(c) = last {
            out[n] = (c + LATTICE).min((axis_end - from).abs());
        }
    }
    out
}

/// The plan of one deck. `planned` has the decks it meets or passes
/// over, where they could be planned first (`order`).
pub fn plan(spans: &Spans, span: &Span, planned: &HashMap<i64, Planned>, terrain: &dyn Fn(f64, f64) -> Option<f64>) -> Result<Planned, String> {
    ramped(spans, span, planned, terrain, [0.0, 0.0])
}

/// The plan of one deck with a walled ramp of `ramps` metres beyond
/// each end, along the axis and the road's profile (`ramps`).
pub fn ramped(spans: &Spans, span: &Span, planned: &HashMap<i64, Planned>, terrain: &dyn Fn(f64, f64) -> Option<f64>, ramps: [f64; 2]) -> Result<Planned, String> {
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
    // The mapped ends: the ground, or a deck in the air, with that
    // deck's grade along this one's axis there, towards larger stations.
    let design = grade::design(first.class);
    let mapped_end = |n: usize| -> (Sourced<f64>, Option<f64>) {
        let station = span.mapped[n];
        match &span.ends[n] {
            End::Portal { height } => (sourced(*height, Basis::Measured, "lidar pavement at the mapped tunnel mouth"), None),
            End::Ground { height } => (sourced(*height, Basis::Measured, "the terrain the road is drawn on, at the deck's end"), None),
            End::Deck { span: other, station: there } => {
                // Five metres on beyond the end, onto the other deck.
                let out = if n == 0 { station - JOINT_LOOK } else { station + JOINT_LOOK };
                let on = planned.get(other).and_then(|p| Some((height_on(p, point(station, ground(station)))?, height_on(p, point(out, ground(station)))?)));
                match on {
                    Some((h, beyond)) => {
                        let slope = if n == 0 { (h - beyond) / JOINT_LOOK } else { (beyond - h) / JOINT_LOOK };
                        (sourced(h, Basis::Rule, format!("the roadway of deck {other}, which this one leaves or joins in the air")), Some(slope.clamp(-design.fallback, design.fallback)))
                    }
                    None => {
                        // The two decks each wait on the other: the
                        // height both clearances ask of the joint.
                        let mine = joint_need(&clearance_needs(spans, span, planned, jurisdiction), station, step, &design);
                        let theirs = spans.get(*other).map_or(f64::NEG_INFINITY, |o| {
                            let d = grade::design(o.ways.first().and_then(|w| described(&w.tags, jurisdiction).ok()).map_or(first.class, |d| d.class));
                            joint_need(&clearance_needs(spans, o, planned, jurisdiction), there + o.mapped[0], spans.step, &d)
                        });
                        let h = ground(station).max(mine).max(theirs);
                        (sourced(h, Basis::Rule, format!("deck {other}, which it meets in the air, waits on this one: the height both decks' clearances ask of the joint")), Some(0.0))
                    }
                }
            }
        }
    };
    let mapped_ends = [mapped_end(0), mapped_end(1)];
    let surveyed = !span.surveyed.is_empty();
    let typical = if railway { 25.0 } else if is_slab(span) { 12.0 } else { 30.0 };

    // The deck is the mapped bridge: beyond it the road is on the
    // ground, which the terrain is shaped to (`crate::embankment`).
    let extent = beyond_crossings(span, paired_extent(spans, span, &line));

    // What passes under: the clearance each asks for.
    let asked = asked_clearances(spans, span, planned, extent, jurisdiction);
    let [s0, s1] = extent;
    let length = s1 - s0;
    let span_count = |[s0, s1]: [f64; 2]| -> Sourced<u32> {
        match &span.inventory {
            // The inventory's count where its structure is this deck's
            // alone, as long as the mapped bridge; otherwise its mean
            // span over the deck's length (items 45, 46 and 49).
            Some(m) if m.record.spans() > 0 && m.record.structure_length > 0.0 => {
                let mean = m.record.structure_length / f64::from(m.record.spans());
                let alone = (0.8..=1.25).contains(&((s1 - s0) / m.record.structure_length));
                if alone {
                    sourced(m.record.spans(), Basis::Inventory, format!("National Bridge Inventory, items 45 and 46, structure {}", m.record.structure_number.trim()))
                } else {
                    // A structure's count takes in every roadway of it,
                    // ramps and all: its mean span is held to between
                    // half its longest span and the longest (item 48).
                    let longest = m.record.max_span;
                    let span = if longest > 0.0 { mean.clamp(longest / 2.0, longest) } else { mean };
                    let n = (((s1 - s0) / span).round() as u32).max(1);
                    sourced(n, Basis::Inventory, format!("National Bridge Inventory, structure {}: its mean span, items 45, 46 and 49, {mean:.1} m, held to between half and all of its longest, item 48, {longest:.1} m, over this deck's {:.0} m", m.record.structure_number.trim(), s1 - s0))
                }
            }
            _ => {
                let n = (((s1 - s0) / typical).round() as u32).max(1);
                sourced(n, Basis::Rule, format!("chosen: a span for each {typical:.0} m"))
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
        let source = span_count([s0, s1]);
        let mut piers = piers_for(length, source.value, &keep_out);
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
    let (stations, cuts, longest, mut depth, material, count_source) = layout(extent);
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
    let overlapped = |d: f64| -> f64 {
        let from_end = |o: f64, d: f64| if o <= 0.0 { 0.0 } else { (1.0 - (d - o).max(0.0) / girder::EASE).clamp(0.0, 1.0) };
        UNDER * from_end(overlaps[0], d).max(from_end(overlaps[1], length - d))
    };
    // A crossing under the overlap asks for `UNDER` more: the roadway
    // there is drawn that much lower.
    let rule_needs: Vec<Need> = asked.iter().map(|(n, under, clear)| Need { at: span.crossings[*n].station, reach: span.crossings[*n].reach, height: under + clear.value + { let d = span.crossings[*n].station - s0; let r = span.crossings[*n].reach + step; overlapped(d - r).max(overlapped(d + r)) } + run_at(span.crossings[*n].station).map_or(depth.value, |run| run.section.depth) }).collect();

    // The road's profile along the whole axis, approaches and deck
    // (`crate::grade`): at or above what the crossings ask, the survey
    // where there is one, and the ground beyond the deck; held to the
    // other deck's roadway where it meets one in the air, and down to
    // the ground at the axis's ends.
    let samples_all = ((span.length / PROFILE_STEP).ceil() as usize).max(1);
    let fine = span.length / samples_all as f64;
    let at_all = |k: usize| k as f64 * fine;
    let mut lower = vec![f64::NEG_INFINITY; samples_all + 1];
    let mut upper = vec![f64::INFINITY; samples_all + 1];
    let survey_at = |s: f64| -> Option<f64> {
        let points = &span.surveyed;
        let n = points.partition_point(|p| p[0] <= s);
        (n > 0 && n < points.len()).then(|| {
            let (a, b) = (points[n - 1], points[n]);
            a[1] + (b[1] - a[1]) * (s - a[0]) / (b[0] - a[0]).max(1e-9)
        })
    };
    // A deck spans what is under it: it does not sag below the straight
    // line between the heights its ends meet, the ground's or another
    // deck's.
    let anchor = |n: usize| match &span.ends[n] {
        End::Deck { .. } | End::Portal { .. } if extent[n] == span.mapped[n] => mapped_ends[n].0.value,
        _ => ground(extent[n]),
    };
    let anchors = [anchor(0), anchor(1)];
    let chord = |s: f64| anchors[0] + (anchors[1] - anchors[0]) * ((s - s0) / (s1 - s0).max(1e-9)).clamp(0.0, 1.0);
    // Never under the ground. Beyond `NEAR_GROUND` of the deck the
    // ground is the road as the survey of the terrain measured it, at
    // whatever grade it has: it holds the profile up only where it is,
    // not at the design's grade before and after it, which would raise
    // a road that climbs a hill steeper than the rule above its ground
    // (`floor`).
    let mut floor = vec![f64::NEG_INFINITY; samples_all + 1];
    for k in 0..=samples_all {
        let s = at_all(k);
        floor[k] = ground(s);
        if (s0 - NEAR_GROUND..=s1 + NEAR_GROUND).contains(&s) {
            lower[k] = ground(s);
        }
        if (s0..=s1).contains(&s) {
            lower[k] = lower[k].max(chord(s));
        }
        // Over the crossing's reach and a sample of each grid either
        // side, so that the deck's sections between them clear it too.
        for need in &rule_needs {
            if (s - need.at).abs() <= need.reach + step + fine {
                lower[k] = lower[k].max(need.height);
            }
        }
    }
    // What holds the profile down, by how firmly: the ground at the
    // axis's ends gives way first, then the survey, never a joint.
    let mut surveyed_upper = vec![f64::INFINITY; samples_all + 1];
    for k in 0..=samples_all {
        if let Some(h) = survey_at(at_all(k)) {
            lower[k] = lower[k].max(h);
            surveyed_upper[k] = h + SURVEY_SLACK;
        }
    }
    let nearest = |s: f64| ((s / fine).round() as usize).min(samples_all);
    // The ends of the axis are on the ground where a road runs on.
    let mut axis_upper = vec![f64::INFINITY; samples_all + 1];
    for (k, n) in [(0usize, 0usize), (samples_all, 1)] {
        let at_end = if n == 0 { s0 <= 1e-6 } else { s1 >= span.length - 1e-6 };
        match (&span.ends[n], at_end) {
            (End::Deck { .. }, true) => {}
            _ => axis_upper[k] = if at_end { mapped_ends[n].0.value } else { ground(at_all(k)) },
        }
    }
    // The approach is the road of the axis alone: the deck's other
    // ways, and its width beyond them, run on beside it by their own
    // lines, or end with the deck.
    let approach_edges = span
        .ways
        .iter()
        .min_by(|a, b| a.offset.abs().total_cmp(&b.offset.abs()))
        .and_then(|w| described(&w.tags, jurisdiction).ok().map(|d| [w.offset - d.width / 2.0, w.offset + d.width / 2.0]))
        .map_or(edges, |[l, r]| [l.max(edges[0]), r.min(edges[1])]);
    // Joints: the height met, and the other deck's grade carried on
    // into this one for `JOINT_LOOK`.
    for n in 0..2 {
        let station = extent[n];
        let (h, slope) = (mapped_ends[n].0.value, mapped_ends[n].1);
        let k = nearest(station);
        match (&span.ends[n], slope) {
            (End::Deck { .. }, Some(slope)) => {
                for j in 0..=samples_all {
                    let d = at_all(j) - station;
                    if d.abs() <= JOINT_LOOK && (if n == 0 { d >= 0.0 } else { d <= 0.0 }) {
                        lower[j] = lower[j].max(h + slope * d);
                    }
                }
                upper[k] = upper[k].min(h);
                lower[k] = lower[k].max(h);
            }
            (End::Portal { .. }, _) => {
                upper[k] = upper[k].min(h);
                lower[k] = lower[k].max(h);
            }
            _ => {}
        }
    }
    // The profile under every bound; where that leaves it short of
    // what is asked from below, without the softer bounds in turn, and
    // at last raised to what is asked.
    let joined = |bounds: &[&Vec<f64>]| -> Vec<f64> { (0..=samples_all).map(|k| bounds.iter().map(|b| b[k]).fold(upper[k], f64::min)).collect() };
    // Short too where a softer bound pulls the road under the ground
    // that the road with only the firm bounds stands on.
    let firm = grade::profile(fine, &lower, &joined(&[]), &design);
    let short = |road: &[f64]| (0..=samples_all).any(|k| road[k] < lower[k].max(floor[k].min(firm[k])) - 0.01);
    let mut road = grade::profile(fine, &lower, &joined(&[&axis_upper, &surveyed_upper]), &design);
    if short(&road) {
        road = grade::profile(fine, &lower, &joined(&[&surveyed_upper]), &design);
    }
    if short(&road) {
        road = firm.clone();
    }
    for ((r, l), f) in road.iter_mut().zip(&lower).zip(&floor) {
        *r = r.max(*l).max(*f);
    }
    // Where the road does not come down to its ground before the
    // axis's end, or before more than the ground holds it up (a
    // crossing's clearance or a joint), on a hill steeper than the rule:
    // there it comes down with the hill. Its height over the ground,
    // the ground's dips filled to the sag curve, falls by the design's
    // grade at least, out from the deck.
    let laid = grade::filled(fine, &floor, design.sag);
    for n in 0..2 {
        // From the sample at or beyond the deck's end: the deck keeps
        // its own.
        let start = if n == 0 { ((s0 / fine).floor().max(0.0) as usize).min(samples_all) } else { ((s1 / fine).ceil() as usize).min(samples_all) };
        let outwards: Vec<usize> = if n == 0 { (0..start).rev().collect() } else { (start + 1..=samples_all).collect() };
        let free: Vec<usize> = outwards.iter().copied().take_while(|&k| lower[k] <= floor[k] + 0.01).collect();
        if free.len() < outwards.len() || free.iter().any(|&k| road[k] - floor[k] < TOLERANCE) {
            continue;
        }
        let mut above = road[start] - laid[start];
        for k in free {
            above = (above - design.grade * fine).max(0.0);
            road[k] = road[k].min(laid[k] + above).max(floor[k]);
            above = road[k] - laid[k];
        }
    }
    // A survey's deck as it is: the rules shape the road around it.
    for (k, r) in road.iter_mut().enumerate() {
        if let Some(h) = survey_at(at_all(k)) {
            *r = h;
        }
    }
    if let Some(k) = road.iter().position(|h| !h.is_finite()) {
        return Err(format!("deck {}: no road profile at {:.1} m", span.id, at_all(k)));
    }
    let road_at = |s: f64| -> f64 {
        let k = ((s / fine).floor() as usize).min(samples_all.saturating_sub(1));
        let t = ((s - at_all(k)) / fine).clamp(0.0, 1.0);
        road[k] + (road[(k + 1).min(samples_all)] - road[k]) * t
    };
    let ends: [Sourced<f64>; 2] = [0, 1].map(|n| {
        let mut end = mapped_ends[n].0.clone();
        let h = road_at(extent[n]);
        if (h - end.value).abs() > 0.005 {
            end = sourced(h, end.basis, format!("{}, raised to the road's profile, {:.2} m above it", end.source, h - end.value));
        }
        end
    });

    // Heights on the axis, in the deck's own stations from s0.
    let samples = (length / step).ceil().max(1.0) as usize;
    let even_step = length / samples as f64;

    // The walled ramps beyond the ends, whole sections long: the
    // description begins `shift` before the deck.
    let ramp_steps = ramps.map(|r| if r > 0.0 { ((r / even_step).round() as i64).max(1) } else { 0 });
    let ramp_lengths = ramp_steps.map(|n| n as f64 * even_step);
    let shift = ramp_lengths[0];
    let total = length + ramp_lengths[0] + ramp_lengths[1];
    let outer = [s0 - ramp_lengths[0], s1 + ramp_lengths[1]];
    let descent = design.grade.max(if paths_only { ADA_RAMP } else { 0.0 });
    // The road's profile, on past the axis's ends at `descent`.
    let on_profile = |s: f64| -> f64 {
        if s < 0.0 {
            road[0] + descent * s
        } else if s > span.length {
            road[samples_all] - descent * (s - span.length)
        } else {
            road_at(s)
        }
    };
    let walled = Walled { edges: approach_edges };

    let planned_ends: [Sourced<f64>; 2] = [0, 1].map(|n| {
        if ramp_steps[n] > 0 {
            return sourced(on_profile(outer[n]), Basis::Rule, "the road's profile at the end of its walled ramp");
        }
        let mut end = ends[n].clone();
        if overlaps[n] > 0.0 {
            end.value -= UNDER;
            end.source = format!("{}, less {UNDER} m where the two overlap", end.source);
        }
        end
    });
    let height_at = |d: f64| -> f64 { road_at(d + s0) - overlapped(d) };
    let profile: Vec<f64> = (0..=samples).map(|k| height_at(k as f64 * even_step)).collect();
    // Where a survey has the roadway, the girders are no deeper than
    // the room it leaves over what passes under and its clearance, item
    // 54B where the inventory gives it; not under a slab's 0.3 m.
    if !span.surveyed.is_empty() && span.girder_runs.is_empty() {
        let room = asked
            .iter()
            .filter(|(n, _, _)| (s0..=s1).contains(&span.crossings[*n].station))
            .map(|(n, under, clear)| {
                let c = &span.crossings[*n];
                let low = [c.station - c.reach, c.station, c.station + c.reach].iter().map(|&s| height_at((s - s0).clamp(0.0, length))).fold(f64::INFINITY, f64::min);
                low - under - clear.value
            })
            .fold(f64::INFINITY, f64::min);
        if room < depth.value {
            depth = sourced(room.max(0.3), Basis::Measured, format!("{}; held to {:.2} m, the room the surveyed roadway leaves over what passes under it and its clearance", depth.source, room.max(0.3)));
        }
    }
    let fills: Vec<[f64; 2]> = Vec::new();
    let structure = [shift, shift + length];
    let walls: Vec<[f64; 2]> = [[0.0, shift], [shift + length, total]].into_iter().filter(|w| w[1] - w[0] > 1e-6).collect();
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
        let mut fall = [-CROWN, -CROWN];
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
    // The road beyond the deck that the terrain is shaped to, and the
    // roads that join it there.
    let grading = grading(span, &line, &road, fine, outer, approach_edges, falls, terrain, &ground, jurisdiction);
    let basis = if span.profile_source.is_some() { bridge::Basis::Interpolated } else if surveyed { bridge::Basis::Surveyed } else { bridge::Basis::Rule };

    // The description: sections evenly spaced (`Bridge::frame` takes
    // them so), and two of road each side.
    let approach = 2i64;
    let mut sections = Vec::new();
    for k in -(approach + ramp_steps[0])..=(samples as i64 + ramp_steps[1] + approach) {
        // From the deck's beginning, and from the description's.
        let d = k as f64 * even_step;
        let station = d + shift;
        let on = (-1e-6..=total + 1e-6).contains(&station);
        let deck = (-1e-6..=length + 1e-6).contains(&d);
        let h = if station < 0.0 {
            planned_ends[0].value
        } else if station > total {
            planned_ends[1].value
        } else if deck {
            height_at(d.clamp(0.0, length))
        } else {
            on_profile(d + s0)
        };
        let t = (d / length).clamp(0.0, 1.0);
        let fall = [falls[0][0] + (falls[1][0] - falls[0][0]) * t, falls[0][1] + (falls[1][1] - falls[0][1]) * t];
        // Under a walled ramp, the lowest ground a cell beside it.
        let beside = if deck {
            ground(d.clamp(0.0, length) + s0)
        } else {
            let (foot, along) = line.at(d + s0);
            let right = along.cross(bridge::up(geodesy::from_ecef(foot)));
            [walled.edges[0] - LATTICE, 0.0, walled.edges[1] + LATTICE]
                .iter()
                .filter_map(|&o| {
                    let g = geodesy::from_ecef(foot + right * o);
                    terrain(g.lat.to_degrees(), g.lon.to_degrees())
                })
                .fold(ground(d + s0), f64::min)
        };
        sections.push(Section {
            station,
            position: point(d + s0, h).to_array(),
            edges: on.then(|| if deck { run_at(d + s0).map_or(edges, |run| [-run.section.width / 2., run.section.width / 2.]) } else { walled.edges }),
            crossfall: on.then_some(fall),
            beside: on.then_some(Beside { height: beside, water: 0.0 }),
            basis: if on { basis } else { bridge::Basis::Ground },
            uncertainty: 0.0,
        });
    }
    let axis_way = ways.iter().map(|(_, w)| w.id).min_by(|a, b| {
        let offset = |id: &i64| span.ways.iter().find(|w| w.id == *id).map_or(f64::INFINITY, |w| w.offset.abs());
        offset(a).total_cmp(&offset(b))
    });
    let bridge_ways: Vec<bridge::Way> = ways
        .iter()
        .map(|(d, w)| bridge::Way {
            id: w.id,
            highway: w.tags.get("highway").or(w.tags.get("railway")).cloned().unwrap_or_default(),
            lanes: Some(d.lanes as u32),
            direction: if d.one_way { w.direction } else { 0 },
            // The way runs on over the deck where the deck is carried on
            // over the road beyond it.
            // The axis's way runs on over the walled ramps too.
            stations: {
                let ramp = |n: usize| if Some(w.id) == axis_way { ramp_lengths[n] } else { 0.0 };
                [if w.stations[0] <= m0 + 0.5 { shift - ramp(0) } else { w.stations[0] - s0 + shift }, if w.stations[1] >= m1 - 0.5 { shift + length + ramp(1) } else { w.stations[1] - s0 + shift }]
            },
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
        length: total,
        step: even_step,
        sections,
        unsurveyed: if surveyed { Vec::new() } else { vec![[0.0, total]] },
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
    let railed = [(structure[0] + overlaps[0]).min(structure[1] - 0.5), (structure[1] - overlaps[1]).max(structure[0] + 0.5)];
    let mut barriers = Vec::new();
    let edge_barrier = |offset: f64| -> Barrier {
        if paths_only {
            Barrier {
                line: vec![[railed[0], offset], [railed[1], offset]],
                height: RAILING,
                foot: RAILING_FOOT,
                top: 0.08,
                material: Material::GalvanizedSteel,
                basis: Basis::Rule,
                source: "a pedestrian railing of 42 in (AASHTO LRFD 13.8.1) at the deck's edge".into(),
            }
        } else {
            Barrier {
                line: vec![[railed[0], offset], [railed[1], offset]],
                height: BARRIER,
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
                stations.extend([k * even_step + shift, (k + 1.) * even_step + shift]);
            }
            stations.sort_by(f64::total_cmp);
            edge.line = stations.into_iter().filter(|s| railed[0] <= *s && *s <= railed[1]).map(|s| {
                let width = run_at(s - shift + s0).unwrap().section.width;
                [s, sign * (edge.foot - width) / 2.]
            }).collect();
        }
    }
    let strips = girder::strips(&description, &barriers, |id| concrete_road(span, id));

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
                station: station + shift,
                basis: if run.is_some() { Basis::Inventory } else { Basis::Rule },
                source: count_source.source.clone(),
                footing: run.and_then(|r| r.section.pedestal).map(|[width, top]| Footing {
                    along: [station + shift - width / 2., station + shift + width / 2.],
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
            stations: r.stations.map(|s| (s - s0 + shift).clamp(structure[0], structure[1])),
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
        poles: span.lamp_posts.iter().cloned().map(|mut p| { p.station += shift - s0; p }).collect(),
        pole_shape: sourced(girder::PoleShape { foot: 0.25, top: 0.14, arm: 0.1, lamp: [0.7, 0.3, 0.12] }, Basis::Rule, if span.lamp_posts.is_empty() { "no poles" } else { "typical tapered lighting standard and tubular arm" }),
        abutments: [ground(s0 + structure[0]) - girder::EMBED, ground(s0 + structure[1]) - girder::EMBED],
        fills: fills
            .iter()
            .map(|&stations| girder::Fill {
                stations,
                slope: sourced(FILL_SLOPE, Basis::Rule, "Caltrans Highway Design Manual, index 304.1: fill slopes 1:2 at the steepest; an embankment the 10 m terrain has smoothed away"),
                walled: None,
            })
            .chain(walls.iter().map(|&stations| girder::Fill {
                stations,
                slope: sourced(0.0, Basis::Rule, "a walled ramp: retaining walls upright"),
                walled: Some(walled),
            }))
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
            [[eased.height(0.0), planned_ends[0].value], [eased.height(total), planned_ends[1].value]]
        },
        grade,
        fills: fills.clone(),
        ramps: ramp_lengths,
        ramp_edges: walled.edges,
        surveyed_off: surveyed.then(|| {
            // The rules' heights: the chord between the mapped ends,
            // raised over what passes under.
            let (e0, e1) = (mapped_ends[0].0.value, mapped_ends[1].0.value);
            let offs: Vec<f64> = span
                .surveyed
                .iter()
                .map(|p| {
                    let rule = (e0 + (e1 - e0) * (p[0] - m0) / (m1 - m0)).max(tent(&rule_needs, step, design.grade, p[0]));
                    (p[1] - rule).abs()
                })
                .collect();
            [offs.iter().sum::<f64>() / offs.len().max(1) as f64, offs.iter().copied().fold(0.0, f64::max)]
        }),
        crossings: cleared,
        inventory: span.inventory.as_ref().map(|m| m.record.structure_number.trim().to_string()),
        unmade: unmade.filter(|_| span.truss_range.is_none()),
    };
    Ok(Planned { bridge: description, plan, summary, grading, approach: approach_edges, ground_ends: [0, 1].map(|n| !matches!(span.ends[n], End::Deck { .. } | End::Portal { .. }) || extent[n] != span.mapped[n]), road, descent })
}

/// Whether a way of a deck has a concrete road: the road's surface
/// where it runs on from the ground, so that the roadway does not change
/// at the deck's ends. Concrete only where every approach is; the way's
/// own tag where the deck has no approach.
pub fn concrete_road(span: &Span, id: i64) -> bool {
    let concrete = |v: &str| matches!(v, "concrete" | "concrete:plates" | "concrete:lanes");
    // The map's tag at each end, where it has one: an untagged road
    // says nothing, and the deck's own tag stands.
    let approaches: Vec<&str> = span.surfaces.iter().flatten().map(|s| s.as_str()).filter(|s| !s.is_empty()).collect();
    if !approaches.is_empty() {
        return approaches.iter().all(|s| concrete(s));
    }
    span.ways.iter().any(|w| w.id == id && w.tags.get("surface").is_some_and(|v| concrete(v)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pier_moved_clear_of_a_road_does_not_crowd_the_next() {
        // Deck 5018672: 82 m in 4 spans, roads under it at 27 to 47 m
        // and 48 to 68 m. The pier at 41 m moves to 26 m, 6 m from the
        // one at 20.5 m: it is dropped, and that span is longer.
        let piers = piers_for(82.0, 4, &[[30.9, 38.5], [27.1, 46.7], [48.6, 67.8]]);
        let mut cuts = vec![0.0];
        cuts.extend(&piers);
        cuts.push(82.0);
        assert!(cuts.windows(2).all(|w| w[1] - w[0] >= 82.0 / 4.0 / 2.0), "{piers:?}");
        assert!(piers.iter().all(|&p| ![[30.9, 38.5], [27.1, 46.7], [48.6, 67.8]].iter().any(|k| p > k[0] && p < k[1])), "{piers:?}");
    }

    #[test]
    fn piers_in_their_places_stay() {
        assert_eq!(piers_for(90.0, 3, &[]), vec![30.0, 60.0]);
    }
}
