//! A girder bridge's shape from its description: the plan, which fills
//! what the description leaves open, and the generator.
//!
//! `plan(bridge)` and `model(bridge, plan, tolerance)` are pure
//! functions. The build runs them (`modeller girder-bridge`) and keeps
//! the plan as `<name>.plan.json` and the model at each tolerance as
//! `<name>.<level>.lmk` (`mesh`).
//!
//! # The plan
//!
//! A description (`bridge`) holds what was measured and nothing else. A
//! shape needs more: where the piers are that no survey saw, how deep
//! the girders are, what colour a line is. The plan is every such
//! number, each with what it rests on (`Basis`) and a sentence saying
//! where it is from (`source`):
//!
//! - `measured`: taken from the description, which took it from a
//!   survey.
//! - `inventory`: from the bridge's record in an inventory.
//! - `rule`: worked out by a rule written here, from a published
//!   standard where the source names one and chosen by eye where it
//!   says "chosen". A rule is what a better source replaces: as-built
//!   drawings, a survey from below, a photograph.
//!
//! The rules, and where each is from:
//!
//! | What | Rule | From |
//! |---|---|---|
//! | Piers nobody saw, among those seen | the inventory's count of main spans, less the spans seen, shared among the stretches without survey; in a stretch, the inventory's longest span over the deck's crest, the others as long as the spans seen, and the two beside the longest sharing what is left | National Bridge Inventory items 45 and 48; the placing is chosen |
//! | Piers of the approaches | the inventory's count of approach spans, shared between the two approaches by their lengths, equal spans in each | item 46; the sharing is chosen |
//! | Piers with no count at all | as far apart as the piers seen; with none seen, 30 m | chosen |
//! | Depth of the superstructure | a share of the longest span of its unit, by material and design | AASHTO LRFD Bridge Design Specifications, table 2.5.2.6.3-1, "Traditional minimum depths for constant depth superstructures" |
//! | Shape of the cross-section | a slab on a body narrower by an eighth of the width each side, at most 2.5 m | chosen |
//! | Footings of unseen piers of the main unit | the median of the footings seen | chosen |
//! | Columns | two under a soffit of 8 m or more, as thick as an eighteenth of the longer span beside, from 0.9 to 3.5 m | chosen |
//! | How far anything goes into the ground or water | 4 m below the ground or water surveyed beside the deck | chosen: more than the drawn ground differs between its levels of detail |
//! | The roadway at each end | eased over the last 10 m, or a third of the deck, to the height it meets: the road drawn on the ground, or another deck (`eased`) | chosen: about an approach slab's length, Caltrans's being 30 ft |
//! | Barrier faces | 9.1 degrees from upright, the top no narrower than 0.15 m | Caltrans Type 60 single-slope barrier (Standard Plan A76A); the top is chosen |
//! | Barriers where none were measured | at both edges, 0.81 m high and 0.45 m wide at the foot | the 32 in safety-shape barrier, AASHTO Roadside Design Guide |
//! | What a strip of deck is | road where a mapped carriageway runs, path where a mapped path is nearest, otherwise bare deck | chosen |
//! | Colour of a line | broken lines white; of the solid lines of a one-way roadway the one on the driver's left yellow, the others white | MUTCD 2009, sections 3A.05 and 3B.06 |
//! | An edge line the survey did not show | as far from its barrier as the roadway's other edge line is from its own | MUTCD 2009, section 3B.07: a freeway has edge lines; the placing is chosen |
//! | Width of a line | 0.15 m | MUTCD 2009, section 3A.06: a normal line is 4 to 6 in wide |
//! | Lines where none were measured | lanes 3.6 m wide or what the roadway has less 0.6 m each side, lane lines of 3.05 m every 12.19 m | AASHTO Green Book lane width; MUTCD 2009 section 3A.06, 10 ft segments and 30 ft gaps |
//! | Poles where no survey looked, or it missed one | where two poles are more than one and a half times as far apart as usual, poles between them as far apart as usual, on alternate sides if the others alternate, each as the poles of its side | chosen |
//! | Pole shafts, arms and lamps | a shaft tapering from 0.25 to 0.14 m, an arm of 0.1 m, a lamp of 0.7 by 0.3 by 0.12 m; an arm the survey did not show is as long as those it did on that side | chosen |
//!
//! Of AASHTO's table, the steel rows (0.040 and 0.032 of the span) were
//! checked against a state's reproduction of it when this was written;
//! the concrete rows are as the table is widely reproduced.
//!
//! # The generator
//!
//! Everything is a cross-section carried along a line (`mesh`): the
//! superstructure of each unit, each barrier, each column. Positions
//! are worked out in WGS 84's earth-centred axes in f64, from the
//! description's own frame at every station, so the deck follows the
//! earth's curve as the description does.
//!
//! A level of detail is the same function at a coarser `tolerance`, not
//! a thinned mesh:
//!
//! - Stations are left out where the deck between its neighbours is
//!   within half the tolerance of straight (Douglas and Peucker).
//! - The slab and its cantilevers become a trapezium, and the crown of
//!   the roadway is left out, where that moves the surface by no more
//!   than half the tolerance.
//! - Round things get as few sides as keep them within a quarter of it.
//! - A part no thicker than `index::left_out(tolerance)` is left out:
//!   by the time the level is drawn, the page has faded it out.
//!
//! Nothing is ever made thinner or narrower: what a part covers of the
//! picture when it is far away must stay what it was.

use std::collections::HashMap;

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::bridge::{Bridge, Section};
use crate::index;
use crate::mesh::{self, Line, Model, Ring, Sweep, Template, TemplateVertex, material, paint};

pub const FORMAT: u32 = 2;

// `EMBED` is the format's (`mesh`): an airport's walls and poles go as
// far into the ground as a bridge's columns.
pub use crate::mesh::EMBED;

/// How far an embankment's sides go into the ground, m: chosen.
pub const FILL_FOOT: f64 = 1.0;

// What a number rests on is any plan's, an airport's too (`basis`).
pub use crate::basis::{Basis, Sourced, sourced};

/// What a part is made of: one of the shared materials, `mesh::material`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Material {
    Concrete,
    PaintedSteel,
    GalvanizedSteel,
}

impl Material {
    fn id(self) -> u8 {
        match self {
            Material::Concrete => material::CONCRETE,
            Material::PaintedSteel => material::PAINTED_STEEL,
            Material::GalvanizedSteel => material::GALVANIZED_STEEL,
        }
    }
}

/// A pier's footing: a block from below the water to `top`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Footing {
    /// Stations, from and to, m.
    pub along: [f64; 2],
    /// Offsets, from and to, m. The survey sees a footing's edges
    /// outside the deck and not its middle; it is taken to reach as
    /// far to one side as to the other.
    pub across: [f64; 2],
    /// Its top, above the ellipsoid, m.
    pub top: f64,
    pub basis: Basis,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pier {
    pub station: f64,
    pub basis: Basis,
    pub source: String,
    pub footing: Option<Footing>,
    /// How many columns, and how thick each is, m: rules.
    pub columns: u32,
    pub diameter: f64,
    /// Cap depth from a drawn bent, including single legs of a shared portal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap_depth: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap_across: Option<[f64; 2]>,
    /// A rectangular painted-steel leg on a tower bent.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub steel_column: bool,
    /// The height the columns and the footing go down to, above the
    /// ellipsoid, m: `EMBED` below what was surveyed beside the deck.
    pub bottom: f64,
}

/// A stretch of superstructure of one depth.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Unit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_width: Option<f64>,
    /// From and to, m.
    pub stations: [f64; 2],
    pub material: Material,
    /// Its longest span, m.
    pub longest_span: f64,
    /// From the roadway on the axis to the soffit, m.
    pub depth: Sourced<f64>,
}

/// The cross-section's proportions: all rules.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    /// How far the slab reaches beyond the body each side, m.
    pub overhang: f64,
    /// The slab's depth at its edge and where it meets the body, m.
    pub edge: f64,
    pub root: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Barrier {
    /// Its middle: station and offset, m, straight between.
    pub line: Vec<[f64; 2]>,
    /// Above the roadway under it, m.
    pub height: f64,
    /// Its width at the foot and at the top, m.
    pub foot: f64,
    pub top: f64,
    pub material: Material,
    pub basis: Basis,
    pub source: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Use {
    Road,
    Path,
    /// Bare deck: under and behind barriers.
    Verge,
    /// A railway's track, on ballast.
    Track,
}

/// A strip of the deck's surface between two barriers, or a barrier
/// and an edge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Strip {
    /// The barriers either side, as indices into `Plan::barriers`;
    /// `None` is the deck's edge.
    pub left: Option<usize>,
    pub right: Option<usize>,
    pub what: Use,
    /// The wearing surface, independent of the load-bearing deck beneath.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub concrete_road: bool,
    /// Which way a road's traffic goes: 1 towards larger stations, -1
    /// towards smaller, 0 both.
    pub direction: i8,
    pub source: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Paint {
    White,
    Yellow,
    /// Not paint: the head of a rail, on a railway's deck.
    Rail,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marking {
    pub offset: f64,
    pub width: f64,
    /// For a broken line: the cycle, the stripe's length and the
    /// station at which a stripe begins, m.
    pub dashes: Option<[f64; 3]>,
    pub paint: Paint,
    /// Of its offset and its stripes. Its colour and width are rules.
    pub basis: Basis,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pole {
    pub station: f64,
    /// The offsets of its shaft and of the end of its arm, m.
    pub foot: f64,
    pub tip: f64,
    /// Its top above the roadway on the axis, m.
    pub top: f64,
    /// Of the shaft's and the arm's offsets; the top is measured.
    pub basis: Basis,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PoleShape {
    /// The shaft's diameter at its foot and at its top, m.
    pub foot: f64,
    pub top: f64,
    pub arm: f64,
    /// The lamp: along the arm, across it, and deep, m.
    pub lamp: [f64; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub format: u32,
    pub name: String,
    pub attribution: Vec<String>,
    /// By station. The abutments, at 0 and the deck's length, are not piers.
    pub piers: Vec<Pier>,
    /// By station; together they are the deck.
    pub units: Vec<Unit>,
    pub shape: Sourced<Shape>,
    /// By offset.
    pub barriers: Vec<Barrier>,
    /// By offset, left to right.
    pub strips: Vec<Strip>,
    pub markings: Vec<Marking>,
    pub poles: Vec<Pole>,
    pub pole_shape: Sourced<PoleShape>,
    /// The heights the abutments at station 0 and at the deck's length
    /// go down to, above the ellipsoid, m.
    pub abutments: [f64; 2],
    /// Where the roadway runs on earth fill rather than on girders, from
    /// and to, m, by station, outside the units: an embankment, or a
    /// walled ramp (`Fill::walled`). Empty for a deck all structure.
    #[serde(default)]
    pub fills: Vec<Fill>,
    /// The height the roadway on the axis meets at each end of the deck,
    /// above the ellipsoid, m: the road drawn on the ground, or another
    /// deck. The deck is eased to it over `EASE` metres (`eased`).
    pub ends: [Sourced<f64>; 2],
}

/// A stretch of roadway on an embankment, or on a walled ramp.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fill {
    /// From and to, m.
    pub stations: [f64; 2],
    /// Its sides' slope, horizontal to vertical: 0 for a walled ramp.
    pub slope: Sourced<f64>,
    /// A walled ramp: retaining walls stand at the edges of the road it
    /// carries, down into the ground, with no piers and no open space
    /// under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub walled: Option<Walled>,
}

/// A walled ramp's road and walls.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Walled {
    /// The edges of the road it carries, offsets from the axis, m: the
    /// faces of its walls.
    pub edges: [f64; 2],
}

/// Concrete receiving this deck's lane markings.
const CONCRETE_ROAD: u8 = 60;

/// The edges and crossfalls at a station, as `across` gives them, but
/// a walled ramp's own edges where one is.
pub fn across_plan(bridge: &Bridge, plan: &Plan, station: f64) -> ([f64; 2], [f64; 2]) {
    let (edges, crossfall) = across(bridge, station);
    let walled = plan.fills.iter().find(|f| f.stations[0] - 1e-6 <= station && station <= f.stations[1] + 1e-6).and_then(|f| f.walled);
    (walled.map_or(edges, |w| w.edges), crossfall)
}

/// How far from each end of a deck its height is eased to what it
/// meets there, m, or a third of the deck where that is less: chosen,
/// about an approach slab's length (Caltrans's are 30 ft).
pub const EASE: f64 = 10.0;

/// The description with the deck's heights eased, at each end, to the
/// height it meets there (`Plan::ends`): by the whole difference at the
/// end, and none `EASE` metres in, straight between. The road before
/// and after is moved by the whole difference, so that the deck's grade
/// at its ends is the grade it has inside them.
pub fn eased(bridge: &Bridge, plan: &Plan) -> Bridge {
    let ease = EASE.min(bridge.length / 3.0).max(1e-3);
    let offsets = [plan.ends[0].value - bridge.height(0.0), plan.ends[1].value - bridge.height(bridge.length)];
    // The whole difference from the first section on the deck back, and
    // from the last on it on: the deck is straight between sections, so
    // its ends, which need not be sections, are then exactly moved.
    let first = bridge.sections.iter().map(|s| s.station).find(|&s| s >= -1e-9).unwrap_or(0.0);
    let last = bridge.sections.iter().map(|s| s.station).filter(|&s| s <= bridge.length + 1e-9).last().unwrap_or(bridge.length);
    let mut out = bridge.clone();
    for section in &mut out.sections {
        let s = section.station;
        let from_start = (1.0 - (s - first) / ease).clamp(0.0, 1.0);
        let from_end = (1.0 - (last - s) / ease).clamp(0.0, 1.0);
        let shift = offsets[0] * from_start + offsets[1] * from_end;
        if shift != 0.0 {
            let mut g = geodesy::from_ecef(section.position());
            g.height += shift;
            section.position = geodesy::to_ecef(g).to_array();
        }
    }
    out
}

impl Plan {
    pub fn from_json(json: &str) -> Result<Plan, String> {
        let plan: Plan = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if plan.format != FORMAT {
            return Err(format!("plan format {}, not {FORMAT}", plan.format));
        }
        Ok(plan)
    }

    /// The unit a station is in; at a joint, the one after it.
    pub fn unit(&self, station: f64) -> &Unit {
        self.units
            .iter()
            .rev()
            .find(|unit| unit.stations[0] <= station)
            .unwrap_or(&self.units[0])
    }
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let n = values.len();
    Some(if n % 2 == 1 { values[n / 2] } else { (values[n / 2 - 1] + values[n / 2]) / 2.0 })
}

/// The deck's edges and crossfalls at a station: straight between the
/// sections either side, the end sections' carried on.
pub fn across(bridge: &Bridge, station: f64) -> ([f64; 2], [f64; 2]) {
    let deck: Vec<&Section> = bridge.deck().filter(|s| s.edges.is_some() && s.crossfall.is_some()).collect();
    let n = deck.partition_point(|s| s.station <= station).clamp(1, deck.len() - 1);
    let (a, b) = (deck[n - 1], deck[n]);
    let t = ((station - a.station) / (b.station - a.station)).clamp(0.0, 1.0);
    let mix = |a: [f64; 2], b: [f64; 2]| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    (mix(a.edges.unwrap(), b.edges.unwrap()), mix(a.crossfall.unwrap(), b.crossfall.unwrap()))
}

/// How far the roadway is above its height on the axis, at an offset.
pub fn rise(crossfall: [f64; 2], offset: f64) -> f64 {
    if offset < 0.0 { -crossfall[0] * offset } else { crossfall[1] * offset }
}

/// The value at `x` of the line through `points`, sorted by x; level
/// beyond its ends.
fn interpolate(points: &[[f64; 2]], x: f64) -> f64 {
    let n = points.partition_point(|p| p[0] <= x);
    match n {
        0 => points[0][1],
        n if n == points.len() => points[n - 1][1],
        n => {
            let (a, b) = (points[n - 1], points[n]);
            a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0])
        }
    }
}

/// A line with the points left out that lie within `tolerance` of the
/// straight line between those kept: Douglas and Peucker's algorithm,
/// with the distance measured at the same x.
fn simplified(points: &[[f64; 2]], tolerance: f64) -> Vec<[f64; 2]> {
    fn keep(points: &[[f64; 2]], tolerance: f64, from: usize, to: usize, kept: &mut Vec<bool>) {
        let (a, b) = (points[from], points[to]);
        let off = |n: usize| (points[n][1] - (a[1] + (b[1] - a[1]) * (points[n][0] - a[0]) / (b[0] - a[0]))).abs();
        if let Some(worst) = (from + 1..to).max_by(|&m, &n| off(m).total_cmp(&off(n))).filter(|&n| off(n) > tolerance) {
            kept[worst] = true;
            keep(points, tolerance, from, worst, kept);
            keep(points, tolerance, worst, to, kept);
        }
    }
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut kept = vec![false; points.len()];
    (kept[0], kept[points.len() - 1]) = (true, true);
    keep(points, tolerance, 0, points.len() - 1, &mut kept);
    points.iter().zip(kept).filter(|(_, kept)| *kept).map(|(p, _)| *p).collect()
}

/// The ground or water surveyed beside the deck nearest a station,
/// above the ellipsoid; without any, 8 m below the roadway there.
fn beside(bridge: &Bridge, station: f64) -> f64 {
    bridge
        .deck()
        .filter_map(|s| s.beside.map(|b| ((s.station - station).abs(), b.height)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(bridge.height(station) - 8.0, |(_, height)| height)
}

/// The depth of a superstructure as a share of its span, by the
/// inventory's codes for its material and design (items 43A and 43B):
/// AASHTO LRFD Bridge Design Specifications, table 2.5.2.6.3-1,
/// "Traditional minimum depths for constant depth superstructures",
/// the depth with the deck. Simple spans for the codes that say so,
/// continuous for those that say that.
pub fn depth_ratio(material_code: &str, design_code: &str) -> (f64, &'static str) {
    let slab = design_code == "01";
    let tee = matches!(design_code, "04" | "22");
    match material_code {
        "3" => (0.040, "steel, simple spans: 0.040 of the span"),
        "4" => (0.032, "steel, continuous spans: 0.032 of the span"),
        "5" if slab => (0.030, "prestressed concrete slabs, simple spans: 0.030 of the span"),
        "6" if slab => (0.027, "prestressed concrete slabs, continuous spans: 0.027 of the span"),
        "5" => (0.045, "prestressed concrete girders, simple spans: 0.045 of the span"),
        "6" => (0.040, "prestressed concrete girders, continuous spans: 0.040 of the span"),
        "1" if tee => (0.070, "reinforced concrete T-beams, simple spans: 0.070 of the span"),
        "2" if tee => (0.065, "reinforced concrete T-beams, continuous spans: 0.065 of the span"),
        "1" => (0.060, "reinforced concrete box beams, simple spans: 0.060 of the span"),
        "2" => (0.055, "reinforced concrete box beams, continuous spans: 0.055 of the span"),
        _ => (0.045, "no material on record: as prestressed concrete girders of simple spans, 0.045 of the span"),
    }
}

const TABLE: &str = "AASHTO LRFD Bridge Design Specifications, table 2.5.2.6.3-1";

/// The stations that cut `from..to` into `count` equal spans, without
/// the ends.
fn equal(from: f64, to: f64, count: usize) -> Vec<f64> {
    (1..count).map(|n| from + (to - from) * n as f64 / count as f64).collect()
}

/// Shares `count` among `lengths` in proportion, each at least one:
/// the largest remainders get what rounding down leaves over.
fn shared(count: usize, lengths: &[f64]) -> Vec<usize> {
    let total: f64 = lengths.iter().sum();
    let exact: Vec<f64> = lengths.iter().map(|l| count as f64 * l / total).collect();
    let mut shares: Vec<usize> = exact.iter().map(|e| (e.floor() as usize).max(1)).collect();
    let mut order: Vec<usize> = (0..lengths.len()).collect();
    order.sort_by(|&a, &b| (exact[b] - exact[b].floor()).total_cmp(&(exact[a] - exact[a].floor())));
    for &n in order.iter().cycle().take(count.saturating_sub(shares.iter().sum())) {
        shares[n] += 1;
    }
    shares
}

/// A pier's place and what it rests on, before its columns are sized.
struct Placed {
    station: f64,
    basis: Basis,
    source: String,
    footing: Option<Footing>,
}

/// Where the piers are, and the units of superstructure between them.
fn piers_and_units(bridge: &Bridge) -> (Vec<Placed>, Vec<Unit>) {
    const DEFAULT_SPAN: f64 = 30.0;
    let inventory = bridge.inventory.as_ref();
    let length = bridge.length;
    let seen: Vec<Placed> = bridge
        .piers
        .iter()
        .map(|p| {
            let reach = p.across[0].abs().max(p.across[1].abs());
            Placed {
                station: p.station,
                basis: Basis::Measured,
                source: format!("lidar: {} returns from its footing", p.returns),
                footing: Some(Footing { along: p.along, across: [-reach, reach], top: p.height, basis: Basis::Measured }),
            }
        })
        .collect();
    let material = |structure: Option<&crate::nbi::Structure>| match structure.map(|s| s.material_code.as_str()) {
        Some("3" | "4") => Material::PaintedSteel,
        _ => Material::Concrete,
    };
    let depth = |structure: Option<&crate::nbi::Structure>, span: f64| {
        let (ratio, what) = structure.map_or(depth_ratio("", ""), |s| depth_ratio(&s.material_code, &s.design_code));
        sourced(ratio * span, Basis::Rule, format!("{TABLE}: {what}, here {span:.1} m"))
    };
    let rule = |station: f64, source: &str, footing: Option<Footing>| Placed { station, basis: Basis::Rule, source: source.into(), footing };

    let mut piers: Vec<Placed> = Vec::new();
    // The main unit: from the first pier seen to the last.
    let main = if seen.len() >= 2 {
        let stations: Vec<f64> = seen.iter().map(|p| p.station).collect();
        let gaps: Vec<f64> = stations.windows(2).map(|w| w[1] - w[0]).collect();
        let usual = median(gaps.clone()).unwrap();
        let holes: Vec<usize> = (0..gaps.len()).filter(|&n| gaps[n] > 1.5 * usual).collect();
        let shown = gaps.len() - holes.len();
        let lengths: Vec<f64> = holes.iter().map(|&n| gaps[n]).collect();
        let counts = match inventory.map(|i| i.main_spans as usize) {
            Some(spans) if spans >= shown + holes.len() && !holes.is_empty() => shared(spans - shown, &lengths),
            _ => lengths.iter().map(|l| (l / usual).round().max(1.0) as usize).collect(),
        };
        // A footing for a pier nobody saw: as its neighbours'.
        let footings: Vec<Footing> = seen.iter().filter_map(|p| p.footing).collect();
        let like = |station: f64| {
            let half_along = median(footings.iter().map(|f| (f.along[1] - f.along[0]) / 2.0).collect())?;
            let reach = median(footings.iter().map(|f| f.across[1]).collect())?;
            let top = median(footings.iter().map(|f| f.top).collect())?;
            Some(Footing { along: [station - half_along, station + half_along], across: [-reach, reach], top, basis: Basis::Rule })
        };
        let mut all: Vec<Placed> = Vec::new();
        let mut seen = seen.into_iter();
        all.push(seen.next().unwrap());
        for (n, next) in seen.enumerate() {
            if let Some(hole) = holes.iter().position(|&h| h == n) {
                let (from, to, count) = (stations[n], stations[n + 1], counts[hole]);
                // The inventory's longest span, if it is longer than those
                // seen, is here: over the crest, where the deck is highest.
                // A continuous girder's spans beside its longest are longer
                // than the rest, so the two beside it share what the others,
                // as long as the spans seen, leave; if that makes them
                // shorter than those, all the others are equal instead.
                let longest = inventory.map(|i| i.max_span).filter(|&l| count >= 2 && l > 1.2 * usual && l < to - from);
                let flank = longest.filter(|_| count >= 3).map(|l| (to - from - l - (count - 3) as f64 * usual) / 2.0).filter(|f| (usual..=1.4 * usual).contains(f));
                let others = longest.map(|l| (to - from - l) / (count - 1) as f64).filter(|o| (0.6 * usual..=1.4 * usual).contains(o));
                let between = match (longest, flank.map(|f| (usual, f)).or(others.map(|o| (o, o)))) {
                    (Some(longest), Some((others, flank))) => {
                        let crest = bridge
                            .deck()
                            .filter(|s| s.station > from && s.station < to)
                            .max_by(|a, b| a.height().total_cmp(&b.height()))
                            .map_or((from + to) / 2.0, |s| s.station);
                        // How many spans come before the longest.
                        let start = |k: usize| from + k.saturating_sub(1) as f64 * others + if k > 0 { flank } else { 0.0 };
                        let before = (0..count)
                            .filter(|&k| flank == others || (k >= 1 && k + 2 <= count))
                            .min_by(|&a, &b| {
                                let off = |k: usize| (start(k) + longest / 2.0 - crest).abs();
                                off(a).total_cmp(&off(b))
                            })
                            .unwrap();
                        let source = format!(
                            "National Bridge Inventory: {} main spans, of which the survey shows {shown}; of the {count} here the longest, {longest} m, over the deck's crest, the spans beside it {flank:.1} m and the rest {others:.1} m",
                            shown + counts.iter().sum::<usize>(),
                        );
                        let mut at = from;
                        let cuts: Vec<f64> = (0..count - 1)
                            .map(|k| {
                                at += if k == before {
                                    longest
                                } else if k + 1 == before || k == before + 1 {
                                    flank
                                } else {
                                    others
                                };
                                at
                            })
                            .collect();
                        (cuts, source)
                    }
                    _ => (
                        equal(from, to, count),
                        format!("{count} equal spans between the piers the survey shows: {}", if inventory.is_some() { "the inventory's count of main spans" } else { "as far apart as those" }),
                    ),
                };
                all.extend(between.0.into_iter().map(|station| rule(station, &between.1, like(station))));
            }
            all.push(next);
        }
        let spans: Vec<f64> = all.windows(2).map(|w| w[1].station - w[0].station).collect();
        let longest = spans.iter().copied().fold(0.0, f64::max);
        let structure = inventory.map(|i| &i.main);
        let unit = Unit {
            box_width: None,
            stations: [all[0].station, all[all.len() - 1].station],
            material: material(structure),
            longest_span: longest,
            depth: depth(structure, longest),
        };
        piers = all;
        Some((unit, usual))
    } else {
        piers.extend(seen);
        None
    };

    // The approaches: before the main unit and after it, or the whole
    // deck where there is no main unit to tell.
    let stretches: Vec<[f64; 2]> = match &main {
        Some((unit, _)) => vec![[0.0, unit.stations[0]], [unit.stations[1], length]],
        None => vec![[0.0, length]],
    };
    let lengths: Vec<f64> = stretches.iter().map(|s| s[1] - s[0]).collect();
    let live: Vec<usize> = (0..stretches.len()).filter(|&n| lengths[n] > 1.0).collect();
    let live_lengths: Vec<f64> = live.iter().map(|&n| lengths[n]).collect();
    let counted = match (&main, inventory) {
        (Some(_), Some(i)) if i.approach_spans as usize >= live.len() && !live.is_empty() => Some((i.approach_spans as usize, "National Bridge Inventory: its count of approach spans, shared between the approaches by their lengths, equal spans in each")),
        (None, Some(i)) if i.spans() > 0 => Some((i.spans() as usize, "National Bridge Inventory: its count of spans, all equal")),
        _ => None,
    };
    let usual = main.as_ref().map_or(DEFAULT_SPAN, |(_, usual)| *usual);
    let (counts, source) = match counted {
        Some((count, source)) => (shared(count, &live_lengths), source.to_string()),
        None => (live_lengths.iter().map(|l| (l / usual).round().max(1.0) as usize).collect(), format!("no count of spans: {usual:.0} m apart")),
    };
    let structure = inventory.map(|i| match (&main, &i.approach) {
        (Some(_), Some(approach)) => approach,
        _ => &i.main,
    });
    let mut units: Vec<Unit> = Vec::new();
    for (&n, &count) in live.iter().zip(&counts) {
        let [from, to] = stretches[n];
        piers.extend(equal(from, to, count).into_iter().map(|station| rule(station, &source, None)));
        let span = (to - from) / count as f64;
        units.push(Unit { box_width: None, stations: [from, to], material: material(structure), longest_span: span, depth: depth(structure, span) });
    }
    units.extend(main.map(|(unit, _)| unit));
    units.sort_by(|a, b| a.stations[0].total_cmp(&b.stations[0]));
    piers.sort_by(|a, b| a.station.total_cmp(&b.station));
    (piers, units)
}

/// The slope of a barrier's faces from upright: Caltrans's Type 60
/// single-slope concrete barrier, 9.1 degrees (Standard Plan A76A).
const BARRIER_SLOPE: f64 = 9.1;

pub(crate) fn barriers(bridge: &Bridge) -> Vec<Barrier> {
    let narrowed = |foot: f64, height: f64| (foot - 2.0 * height * BARRIER_SLOPE.to_radians().tan()).max(0.15f64.min(foot));
    if bridge.barriers.is_empty() {
        // The 32 in safety-shape barrier at both edges.
        let (height, foot) = (0.81, 0.45);
        let edge = |side: usize, sign: f64| {
            let line: Vec<[f64; 2]> = bridge.deck().filter_map(|s| Some([s.station, s.edges?[side] - sign * foot / 2.0])).collect();
            Barrier {
                line: simplified(&line, 0.1),
                height,
                foot,
                top: narrowed(foot, height),
                material: Material::Concrete,
                basis: Basis::Rule,
                source: "none measured: the 32 in safety-shape barrier (AASHTO Roadside Design Guide) at the deck's edge".into(),
            }
        };
        return vec![edge(0, -1.0), edge(1, 1.0)];
    }
    bridge
        .barriers
        .iter()
        .map(|barrier| {
            let mut line: Vec<[f64; 2]> = barrier.points.iter().map(|p| [p.station, p.offset]).collect();
            // A barrier seen to within two sections of the deck's end runs to it.
            let reach = 2.0 * bridge.step;
            if line[0][0] <= reach {
                line.insert(0, [0.0, line[0][1]]);
            }
            if line[line.len() - 1][0] >= bridge.length - reach {
                line.push([bridge.length, line[line.len() - 1][1]]);
            }
            line.dedup_by(|b, a| b[0] <= a[0]);
            let height = median(barrier.points.iter().map(|p| p.height).collect()).unwrap();
            // A lidar pulse is a few decimetres wide, and widens what it lands on.
            let foot = median(barrier.points.iter().map(|p| p.width).collect()).unwrap().clamp(0.25, 0.9);
            let railing = height > 1.1;
            Barrier {
                // Straight within what the survey scatters by.
                line: simplified(&line, 0.15),
                height,
                foot,
                top: narrowed(foot, height),
                material: if railing { Material::GalvanizedSteel } else { Material::Concrete },
                basis: Basis::Measured,
                source: format!(
                    "lidar: its place, height and width at the foot. Rules: faces {BARRIER_SLOPE} degrees from upright (Caltrans Type 60); {}",
                    if railing { "higher than 1.1 m, so a steel railing" } else { "no higher than 1.1 m, so concrete" }
                ),
            }
        })
        .collect()
}

/// Where a barrier is at a station.
fn barrier_offset(barrier: &Barrier, station: f64) -> f64 {
    interpolate(&barrier.line, station)
}

/// A barrier's offset on average, for telling what is beside what.
fn mean_offset(barrier: &Barrier) -> f64 {
    barrier.line.iter().map(|p| p[1]).sum::<f64>() / barrier.line.len() as f64
}

fn is_path(highway: &str) -> bool {
    matches!(highway, "cycleway" | "footway" | "path" | "pedestrian" | "steps" | "bridleway")
}

fn is_track(highway: &str) -> bool {
    matches!(highway, "rail" | "light_rail" | "subway" | "narrow_gauge")
}

pub(crate) fn strips(bridge: &Bridge, barriers: &[Barrier], concrete: impl Fn(i64) -> bool) -> Vec<Strip> {
    let (edges, _) = across(bridge, bridge.length / 2.0);
    let bounds: Vec<(Option<usize>, f64)> = std::iter::once((None, edges[0]))
        .chain(barriers.iter().enumerate().map(|(n, b)| (Some(n), mean_offset(b))))
        .chain(std::iter::once((None, edges[1])))
        .collect();
    let mut strips: Vec<(Strip, [f64; 2])> = bounds
        .windows(2)
        .map(|w| {
            let strip = Strip { left: w[0].0, right: w[1].0, what: Use::Verge, concrete_road: false, direction: 0, source: "nothing mapped runs here: bare deck".into() };
            (strip, [w[0].1, w[1].1])
        })
        .collect();
    let off = |range: [f64; 2], offset: f64| (range[0] - offset).max(offset - range[1]).max(0.0);
    for way in bridge.ways.iter().filter(|w| !is_path(&w.highway)) {
        if let Some((strip, _)) = strips.iter_mut().min_by(|a, b| off(a.1, way.offset).total_cmp(&off(b.1, way.offset))) {
            let what = if is_track(&way.highway) { Use::Track } else { Use::Road };
            *strip = Strip { what, concrete_road: what == Use::Road && concrete(way.id), direction: way.direction, source: format!("OpenStreetMap way {}, {}", way.id, way.highway), ..strip.clone() };
        }
    }
    // A mapped path belongs to the nearest strip wide enough to walk on
    // that is not a road: the map is some metres off.
    for way in bridge.ways.iter().filter(|w| is_path(&w.highway)) {
        let free = strips.iter_mut().filter(|(strip, range)| !matches!(strip.what, Use::Road | Use::Track) && range[1] - range[0] >= 1.2);
        if let Some((strip, _)) = free.min_by(|a, b| off(a.1, way.offset).total_cmp(&off(b.1, way.offset))) {
            *strip = Strip { what: Use::Path, source: format!("OpenStreetMap way {}, {}: the nearest strip that is not a road", way.id, way.highway), ..strip.clone() };
        }
    }
    strips.into_iter().map(|(strip, _)| strip).collect()
}

/// The width of a painted line, m: MUTCD 2009, section 3A.06, "a normal
/// line is 4 to 6 inches wide"; 6 in.
const LINE_WIDTH: f64 = 0.15;

fn markings(bridge: &Bridge, barriers: &[Barrier], strips: &[Strip]) -> Result<Vec<Marking>, String> {
    let (edges, _) = across(bridge, bridge.length / 2.0);
    let mut out = Vec::new();
    for strip in strips.iter().filter(|s| s.what == Use::Road) {
        // The faces of what bounds the roadway.
        let face = |barrier: Option<usize>, edge: f64, sign: f64| barrier.map_or(edge, |n| mean_offset(&barriers[n]) + sign * barriers[n].foot / 2.0);
        let (left, right) = (face(strip.left, edges[0], 1.0), face(strip.right, edges[1], -1.0));
        let measured: Vec<&crate::bridge::Marking> = bridge.markings.iter().filter(|m| m.offset > left && m.offset < right).collect();
        if let Some(line) = measured.iter().find(|m| m.spread > 0.2) {
            return Err(format!(
                "the line at {:.2} m strays {:.2} m along the deck: lines that are not parallel to the axis are not drawn yet",
                line.offset, line.spread
            ));
        }
        // The driver's left: the side of smaller offsets going towards
        // larger stations.
        let yellow_side = match strip.direction {
            1 => Some(left),
            -1 => Some(right),
            _ => None,
        };
        let solid: Vec<f64> = measured.iter().filter(|m| m.dashes.is_none()).map(|m| m.offset).collect();
        let colour = |offset: f64, dashed: bool| match yellow_side {
            _ if dashed => (Paint::White, "broken, so a white lane line (MUTCD 3A.05)"),
            Some(side) if (offset - side).abs() < (offset - (left + right - side)).abs() && solid.iter().all(|&o| (o - side).abs() >= (offset - side).abs()) => {
                (Paint::Yellow, "the solid line on the driver's left of a one-way roadway: yellow (MUTCD 3B.06)")
            }
            _ => (Paint::White, "solid and not on the driver's left: white (MUTCD 3B.06)"),
        };
        if measured.is_empty() {
            // Nothing measured: lanes side by side in the middle.
            let lanes = bridge
                .ways
                .iter()
                .filter(|w| !is_path(&w.highway) && w.offset > left && w.offset < right)
                .filter_map(|w| w.lanes)
                .max()
                .or(bridge.inventory.as_ref().map(|i| (i.lanes_on / strips.iter().filter(|s| s.what == Use::Road).count() as u32).max(1)))
                .unwrap_or(1) as usize;
            let width = 3.6f64.min((right - left - 1.2) / lanes as f64);
            let first = (left + right) / 2.0 - width * lanes as f64 / 2.0;
            for n in 0..=lanes {
                let offset = first + n as f64 * width;
                let dashed = n > 0 && n < lanes;
                let (paint, why) = colour(offset, dashed);
                out.push(Marking {
                    offset,
                    width: LINE_WIDTH,
                    dashes: dashed.then_some([12.19, 3.05, 0.0]),
                    paint,
                    basis: Basis::Rule,
                    source: format!("none measured: {lanes} lanes of {width:.2} m in the middle of the roadway, lane lines of 10 ft every 40 ft (MUTCD 3A.06); {why}"),
                });
            }
            continue;
        }
        for line in &measured {
            let (paint, why) = colour(line.offset, line.dashes.is_some());
            out.push(Marking {
                offset: line.offset,
                width: LINE_WIDTH,
                dashes: line.dashes.map(|d| [d.cycle, d.stripe, d.phase]),
                paint,
                basis: Basis::Measured,
                source: format!("lidar intensity: its offset{}. Rules: {why}; 0.15 m wide (MUTCD 3A.06)", if line.dashes.is_some() { " and its stripes" } else { "" }),
            });
        }
        // A one-way roadway has an edge line each side (MUTCD 3B.07).
        // One the survey did not show is put as far from its barrier as
        // the other is from its own.
        let near = |side: f64| solid.iter().copied().find(|&o| (o - side).abs() < 1.5);
        if strip.direction != 0 {
            for (missing, other) in [(left, right), (right, left)] {
                if let (None, Some(there)) = (near(missing), near(other)) {
                    let offset = missing + (other - there);
                    let (paint, _) = if Some(missing) == yellow_side { (Paint::Yellow, ()) } else { (Paint::White, ()) };
                    out.push(Marking {
                        offset,
                        width: LINE_WIDTH,
                        dashes: None,
                        paint,
                        basis: Basis::Rule,
                        source: format!(
                            "the survey shows no edge line here: a freeway has one each side (MUTCD 3B.07), put {:.2} m from its barrier as the other is",
                            (other - there).abs()
                        ),
                    });
                }
            }
        }
    }
    out.sort_by(|a, b| a.offset.total_cmp(&b.offset));
    Ok(out)
}

fn poles(bridge: &Bridge, barriers: &[Barrier]) -> Vec<Pole> {
    // The survey shows some arms whole, some in part and some not at
    // all. The usual arm on each side of the deck is the median of
    // those of 1.5 m and more; an arm shorter than four fifths of that
    // was not seen whole, and is as long as the usual one, or 3.5 m
    // where none were seen.
    let length = |pole: &crate::bridge::Pole| pole.foot.zip(pole.tip).map(|(foot, tip)| (foot - tip).abs());
    let arm = |side: f64| {
        let arms = bridge.poles.iter().filter(|p| p.foot.is_some_and(|foot| foot * side > 0.0)).filter_map(length).filter(|&arm| arm >= 1.5);
        median(arms.collect()).unwrap_or(3.5)
    };
    let seen = |pole: &&crate::bridge::Pole| length(pole).is_some_and(|arm_seen| arm_seen >= 0.8 * arm(pole.foot.unwrap().signum()));
    let mut poles: Vec<Pole> = bridge
        .poles
        .iter()
        .map(|pole| {
            let side = pole.foot.unwrap_or(pole.offset).signum();
            match (pole.foot, pole.tip) {
                (Some(foot), Some(tip)) if seen(&pole) => Pole { station: pole.station, foot, tip, top: pole.above_deck, basis: Basis::Measured },
                (Some(foot), _) => Pole { station: pole.station, foot, tip: foot - side * arm(side), top: pole.above_deck, basis: Basis::Rule },
                _ => {
                    // On the outermost barrier of its side, or the edge.
                    let (edges, _) = across(bridge, pole.station);
                    let edge = if side < 0.0 { edges[0] + 0.3 } else { edges[1] - 0.3 };
                    let foot = barriers
                        .iter()
                        .map(|b| barrier_offset(b, pole.station))
                        .filter(|o| o * side > 0.0)
                        .max_by(|a, b| a.abs().total_cmp(&b.abs()))
                        .unwrap_or(edge);
                    Pole { station: pole.station, foot, tip: foot - side * arm(side), top: pole.above_deck, basis: Basis::Rule }
                }
            }
        })
        .collect();
    // Where no survey looked there are poles all the same, and the
    // survey misses one here and there: where two are more than one and
    // a half times as far apart as usual, poles go on between them as
    // far apart as elsewhere, on alternate sides if they alternate,
    // each as the poles of its side are.
    let spacing = median(poles.windows(2).map(|w| w[1].station - w[0].station).collect());
    let alternate = poles.windows(2).filter(|w| w[0].foot * w[1].foot < 0.0).count() * 2 > poles.len();
    let usual = |side: f64, of: fn(&Pole) -> f64| median(poles.iter().filter(|p| p.foot * side > 0.0).map(of).collect());
    let mut between = Vec::new();
    for pair in poles.windows(2) {
        let (before, after) = (&pair[0], &pair[1]);
        let Some(spacing) = spacing.filter(|s| after.station - before.station > 1.5 * s) else { continue };
        let count = ((after.station - before.station) / spacing).round() as usize;
        for n in 1..count {
            let side = if alternate && n % 2 == 1 { -before.foot.signum() } else { before.foot.signum() };
            let (Some(foot), Some(top)) = (usual(side, |p| p.foot), usual(side, |p| p.top)) else { continue };
            between.push(Pole {
                station: before.station + (after.station - before.station) * n as f64 / count as f64,
                foot,
                tip: foot - side * arm(side),
                top,
                basis: Basis::Rule,
            });
        }
    }
    poles.extend(between);
    poles.sort_by(|a, b| a.station.total_cmp(&b.station));
    poles
}

/// The plan of a bridge: its description, with what that leaves open
/// filled by the rules of the module's notes. `ends` are the heights
/// the deck meets at its ends (`Plan::ends`); without, its own.
pub fn plan(bridge: &Bridge, ends: Option<[Sourced<f64>; 2]>) -> Result<Plan, String> {
    let (placed, units) = piers_and_units(bridge);
    let (edges, _) = across(bridge, bridge.length / 2.0);
    let width = edges[1] - edges[0];
    let shape = Shape { overhang: (width / 8.0).min(2.5), edge: 0.3, root: 0.45 };
    let barriers = barriers(bridge);
    // FHWA Recording and Coding Guide, item 108A, wearing surface (not item 107,
    // structural deck). Codes 1–4 specify monolithic, integral or overlay concrete.
    let concrete = bridge.inventory.as_ref().and_then(|r| r.items.get("SURFACE_TYPE_108A"))
        .is_some_and(|s| matches!(s.trim(), "1" | "2" | "3" | "4"));
    let strips = strips(bridge, &barriers, |_| concrete);
    let markings = markings(bridge, &barriers, &strips)?;
    let stations: Vec<f64> = std::iter::once(0.0).chain(placed.iter().map(|p| p.station)).chain(std::iter::once(bridge.length)).collect();
    let piers = placed
        .into_iter()
        .enumerate()
        .map(|(n, p)| {
            let span = (stations[n + 1] - stations[n]).max(stations[n + 2] - stations[n + 1]);
            let (edges, _) = across(bridge, p.station);
            Pier {
                cap_depth: None,
                cap_across: None,
                steel_column: false,
                station: p.station,
                basis: p.basis,
                source: p.source,
                footing: p.footing,
                columns: if edges[1] - edges[0] - 2.0 * shape.overhang >= 8.0 { 2 } else { 1 },
                diameter: (span / 18.0).clamp(0.9, 3.5),
                bottom: beside(bridge, p.station) - EMBED,
            }
        })
        .collect();
    Ok(Plan {
        format: FORMAT,
        name: bridge.name.clone(),
        attribution: bridge.attribution.clone(),
        piers,
        units,
        shape: sourced(shape, Basis::Rule, "chosen: a slab on a body narrower by an eighth of the width each side, at most 2.5 m; the slab 0.3 m deep at its edge and 0.45 m at the body"),
        poles: poles(bridge, &barriers),
        barriers,
        strips,
        markings,
        pole_shape: sourced(
            PoleShape { foot: 0.25, top: 0.14, arm: 0.1, lamp: [0.7, 0.3, 0.12] },
            Basis::Rule,
            "chosen: a tapered steel lighting standard with a tubular arm and a flat lamp",
        ),
        abutments: [beside(bridge, 0.0) - EMBED, beside(bridge, bridge.length) - EMBED],
        fills: Vec::new(),
        ends: ends.unwrap_or_else(|| {
            let own = |station: f64| sourced(bridge.height(station), Basis::Measured, "the deck's own height at its end: nothing given to meet");
            [own(0.0), own(bridge.length)]
        }),
    })
}

// ---------------------------------------------------------------------
// The generator.

/// A stretch of a cross-section's outline, in metres across (x, along
/// the ring's `right`) and up (y, along its `up`) from the ring's
/// centre. The outline runs anticlockwise seen with x to the right and
/// y up, so the outside is on the right of the way it goes.
#[derive(Clone, Debug)]
struct Face {
    points: Vec<DVec2>,
    /// The texture coordinate across at each point, m.
    across: Vec<f64>,
    /// How much of the sky each point sees.
    light: Vec<f64>,
    material: u8,
    /// Whether the face is a curve, shaded smoothly: its normals are
    /// then those of the points on a circle about the centre.
    round: bool,
    /// A normal along the sweep's axis instead: the face is an end.
    end: Option<f64>,
}

fn flat(from: DVec2, to: DVec2, material: u8) -> Face {
    Face { points: vec![from, to], across: vec![from.x, to.x], light: vec![1.0, 1.0], material, round: false, end: None }
}

/// A place for a cross-section.
#[derive(Clone, Debug)]
struct Place {
    /// ECEF, m.
    centre: DVec3,
    right: DVec3,
    up: DVec3,
    along: f64,
    light: f64,
    faces: Vec<Face>,
}

/// Axes for a ring whose sweep goes along `axis`: `up` as near `hint`
/// as is square to the axis, and `right` such that `up × right` is the
/// axis.
fn axes(axis: DVec3, hint: DVec3) -> (DVec3, DVec3) {
    let up = (hint - axis * hint.dot(axis)).normalize();
    (axis.cross(up), up)
}

struct Builder {
    origin: DVec3,
    templates: Vec<Template>,
    known: HashMap<Vec<u8>, u16>,
    sweeps: Vec<Sweep>,
}

impl Builder {
    /// Adds the sweep through `places`, which have the same faces with
    /// the same numbers of points. `reach` is half the part's length.
    fn sweep(&mut self, places: &[Place], reach: f64) {
        let count: usize = places[0].faces.iter().map(|f| f.points.len()).sum();
        // Each place's points, about the middle of the box that holds them.
        let framed: Vec<(DVec2, DVec2, Vec<DVec2>)> = places
            .iter()
            .map(|place| {
                let points: Vec<DVec2> = place.faces.iter().flat_map(|f| f.points.iter().copied()).collect();
                let low = points.iter().copied().fold(DVec2::INFINITY, DVec2::min);
                let high = points.iter().copied().fold(DVec2::NEG_INFINITY, DVec2::max);
                ((low + high) / 2.0, (high - low) / 2.0, points)
            })
            .collect();
        let uv = |n: usize| -> Vec<[f32; 2]> {
            let (middle, half, points) = &framed[n];
            let part = |value: f64, half: f64| if half > 0.0 { (value / half) as f32 } else { 0.0 };
            points.iter().map(|p| [part(p.x - middle.x, half.x), part(p.y - middle.y, half.y)]).collect()
        };
        let first = uv(0);
        // A ring that is a point has no shape of its own.
        let shaped = (1..places.len()).filter(|&n| framed[n].1 != DVec2::ZERO).any(|n| uv(n).iter().zip(&first).any(|(a, b)| (a[0] - b[0]).abs() > 2e-4 || (a[1] - b[1]).abs() > 2e-4));

        let (middle, _, _) = framed[0];
        let mut template = Template::default();
        for face in &places[0].faces {
            let base = template.vertices.len();
            for (n, &point) in face.points.iter().enumerate() {
                let normal = match face.end {
                    Some(facing) => [0.0, 0.0, facing as f32],
                    None if face.round => {
                        let out = (point - middle).normalize();
                        [out.x as f32, out.y as f32, 0.0]
                    }
                    None => {
                        let way = (face.points[1] - face.points[0]).normalize();
                        [way.y as f32, -way.x as f32, 0.0]
                    }
                };
                let uv = first[base + n];
                template.vertices.push(TemplateVertex {
                    u: uv[0],
                    v: uv[1],
                    normal,
                    material: face.material,
                    light: face.light[n] as f32,
                    across: face.across[n] as f32,
                });
            }
            let segments = face.points.len() - 1;
            template.edges.extend((0..segments).map(|n| [(base + n) as u16, (base + n + 1) as u16]));
        }
        // Which way round each edge's triangles face is told from the
        // first two places: outwards is the vertex's normal, or for an
        // end the way it faces along the axis.
        let world = |n: usize, vertex: usize| {
            let (place, (_, _, points)) = (&places[n], &framed[n]);
            place.centre + place.right * points[vertex].x + place.up * points[vertex].y
        };
        let axis = places[0].up.cross(places[0].right);
        let facing = |edge: &[u16; 2]| {
            let (a, b) = (edge[0] as usize, edge[1] as usize);
            (world(0, b) - world(0, a)).cross(world(1, b) - world(0, a))
        };
        if let Some(end) = places[0].faces[0].end {
            // An end is one surface: all its triangles go the same way
            // round, the way that makes the whole of it face outwards,
            // so that a hollow in the outline is covered once.
            let whole: DVec3 = template.edges.iter().map(facing).sum();
            if whole.dot(axis * end) < 0.0 {
                template.edges.iter_mut().for_each(|edge| edge.swap(0, 1));
            }
        } else {
            for edge in &mut template.edges {
                let normal = template.vertices[edge[0] as usize].normal;
                let outwards = places[0].right * normal[0] as f64 + places[0].up * normal[1] as f64;
                if facing(edge).dot(outwards) < 0.0 {
                    edge.swap(0, 1);
                }
            }
        }
        let key: Vec<u8> = template
            .vertices
            .iter()
            .flat_map(|v| {
                let mut bytes = Vec::new();
                for value in [v.u, v.v, v.normal[0], v.normal[1], v.normal[2], v.light, v.across] {
                    bytes.extend(value.to_le_bytes());
                }
                bytes.push(v.material);
                bytes
            })
            .chain(template.edges.iter().flat_map(|e| [e[0].to_le_bytes(), e[1].to_le_bytes()].concat()))
            .collect();
        let id = *self.known.entry(key).or_insert_with(|| {
            self.templates.push(template);
            (self.templates.len() - 1) as u16
        });
        let rings = places
            .iter()
            .enumerate()
            .map(|(n, place)| {
                let (middle, half, _) = framed[n];
                Ring {
                    anchor: (place.centre + place.right * middle.x + place.up * middle.y - self.origin).as_vec3(),
                    right: place.right.as_vec3(),
                    up: place.up.as_vec3(),
                    half: [half.x as f32, half.y as f32],
                    along: place.along as f32,
                    light: place.light as f32,
                    shape: if shaped { uv(n) } else { Vec::new() },
                    sky: Vec::new(),
                }
            })
            .collect();
        assert!(count > 0 && places.iter().all(|p| p.faces.iter().map(|f| f.points.len()).sum::<usize>() == count), "every place of a sweep has the same points");
        assert!(count <= u16::MAX as usize && places.len() >= 2);
        self.sweeps.push(Sweep { template: id, reach: reach as f32, rings });
    }

    /// Closes the end of a sweep at `place` with a fan from its outline
    /// to `hub`, facing along the axis (`facing` 1) or against it. The
    /// hub must see the whole outline from inside; without one it is
    /// the middle of the outline's box, which does for any outline
    /// without hollows.
    fn end(&mut self, place: &Place, facing: f64, reach: f64, hub: Option<DVec2>) {
        // The outline once round: where one face ends the next begins.
        let mut lit: Vec<(DVec2, f64)> = place.faces.iter().flat_map(|f| f.points.iter().copied().zip(f.light.iter().copied())).collect();
        lit.dedup_by(|b, a| b.0.distance(a.0) < 1e-6);
        if lit[0].0.distance(lit[lit.len() - 1].0) < 1e-6 {
            lit.pop();
        }
        let points: Vec<DVec2> = lit.iter().map(|l| l.0).collect();
        let mut outline = points.clone();
        outline.push(points[0]);
        let material = place.faces[0].material;
        let light: Vec<f64> = lit.iter().map(|l| l.1).chain(std::iter::once(lit[0].1)).collect();
        let face = Face { across: outline.iter().map(|p| p.x).collect(), light, points: outline, material, round: false, end: Some(facing) };
        let low = points.iter().copied().fold(DVec2::INFINITY, DVec2::min);
        let high = points.iter().copied().fold(DVec2::NEG_INFINITY, DVec2::max);
        let middle = hub.unwrap_or((low + high) / 2.0);
        let rim = Place { faces: vec![face.clone()], ..place.clone() };
        let hub = Place {
            centre: place.centre + place.right * middle.x + place.up * middle.y,
            faces: vec![Face { points: vec![DVec2::ZERO; face.points.len()], ..face }],
            ..place.clone()
        };
        self.sweep(&[rim, hub], reach);
    }
}

/// How much of the sky a point under a deck sees: the share of a level
/// surface's light from an even sky that a strip from `left` to `right`
/// overhead, `below` metres up and endless along, leaves it. The strip
/// takes (sin b - sin a) / 2, a and b being the angles from straight up
/// to its edges (the form factor of an infinite strip).
fn sky(offset: f64, below: f64, left: f64, right: f64) -> f64 {
    if below <= 0.0 {
        return 1.0;
    }
    let sine = |edge: f64| {
        let across = edge - offset;
        across / (across * across + below * below).sqrt()
    };
    1.0 - (sine(right) - sine(left)) / 2.0
}

/// The fewest sides a circle of `radius` needs to stay within a
/// quarter of the tolerance of round, from 3 to 16.
fn sides(radius: f64, tolerance: f64) -> usize {
    let sag = (tolerance / 4.0).min(radius * 0.99);
    ((std::f64::consts::PI / (1.0 - sag / radius).acos()).ceil() as usize).clamp(3, 16)
}

fn circle(radius: f64, count: usize, material: u8) -> Face {
    let points: Vec<DVec2> = (0..=count)
        .map(|n| {
            let angle = std::f64::consts::TAU * (n % count) as f64 / count as f64;
            DVec2::new(angle.cos(), angle.sin()) * radius
        })
        .collect();
    Face {
        across: (0..=count).map(|n| std::f64::consts::TAU * radius * n as f64 / count as f64).collect(),
        light: vec![1.0; count + 1],
        points,
        material,
        round: true,
        end: None,
    }
}

/// A box's outline, anticlockwise from its low corner, as four flat faces.
fn rectangle(low: DVec2, high: DVec2, material: u8) -> Vec<Face> {
    let corners = [low, DVec2::new(high.x, low.y), high, DVec2::new(low.x, high.y)];
    (0..4).map(|n| flat(corners[n], corners[(n + 1) % 4], material)).collect()
}

struct Maker<'a> {
    bridge: &'a Bridge,
    plan: &'a Plan,
    tolerance: f64,
    /// The stations made, from and to: the whole deck, or a piece of it.
    window: [f64; 2],
    builder: Builder,
}

impl Maker<'_> {
    /// Whether a part this thick is left out at this tolerance.
    fn left_out(&self, thickness: f64) -> bool {
        thickness <= index::left_out(self.tolerance)
    }

    /// The deck's own axes at a station: its centre on the roadway, the
    /// way it runs with its grade, and across and up square to that.
    fn deck(&self, station: f64) -> (DVec3, DVec3, DVec3, DVec3) {
        let frame = self.bridge.frame(station);
        let step = self.bridge.step;
        let grade = (self.bridge.height(station + step) - self.bridge.height(station - step)) / (2.0 * step);
        let axis = (frame.along + frame.up * grade).normalize();
        let (right, up) = axes(axis, frame.up);
        (frame.position, axis, right, up)
    }

    /// Where the barriers are at a station, left to right.
    fn barrier_offsets(&self, station: f64) -> Vec<f64> {
        self.plan.barriers.iter().map(|b| barrier_offset(b, station)).collect()
    }

    /// The superstructure's outline at a station, for a unit `depth`
    /// deep, as the faces of `shape`: the slab and its cantilevers, or
    /// with `plain` a trapezium.
    /// The roadway's faces at a station, right to left: a strip between
    /// each two barriers that stand at this level, and the crown on the
    /// axis if `crown`.
    fn roadway(&self, station: f64, [left, right]: [f64; 2], crossfall: [f64; 2], crown: bool) -> Vec<Face> {
        let top = |x: f64| DVec2::new(x, rise(crossfall, x));
        // Every station has the same breaks, so that the outline has the
        // same points all along: a barrier the survey puts on the very
        // edge is kept just inside it.
        let count = self.plan.barriers.len();
        let barriers: Vec<f64> = self
            .barrier_offsets(station)
            .iter()
            .enumerate()
            .map(|(n, &o)| o.clamp(left + 0.05 * (n + 1) as f64, right - 0.05 * (count - n) as f64))
            .collect();
        // Where the barriers are left out of the level, the roadway is
        // not broken where they stand: one face across.
        let standing = self.plan.barriers.iter().any(|b| !self.left_out(b.height.max(b.foot)));
        let mut breaks = if standing { barriers.clone() } else { Vec::new() };
        if crown && self.plan.barriers.iter().all(|b| mean_offset(b).abs() > 0.3) {
            breaks.push(0.0);
        }
        breaks.extend([left, right]);
        breaks.sort_by(|a, b| b.total_cmp(a));
        breaks
            .windows(2)
            .map(|pair| {
                let middle = (pair[0] + pair[1]) / 2.0;
                let strip = barriers.iter().filter(|&&o| o < middle).count();
                let surface = match self.plan.strips.get(strip) {
                    Some(s) if s.concrete_road => CONCRETE_ROAD,
                    Some(s) if s.what == Use::Road => material::ROAD,
                    Some(s) if s.what == Use::Track => material::BALLAST,
                    _ => material::CONCRETE,
                };
                flat(top(pair[0]), top(pair[1]), surface)
            })
            .collect()
    }

    fn outline(&self, station: f64, unit: &Unit, plain: bool, crown: bool) -> Vec<Face> {
        let ([left, right], crossfall) = across(self.bridge, station);
        let shape = self.plan.shape.value;
        let depth = unit.depth.value;
        let top = |x: f64| DVec2::new(x, rise(crossfall, x));
        let body = unit.material.id();
        let lit = |mut face: Face| {
            face.light = face.points.iter().map(|p| sky(p.x, rise(crossfall, p.x) - p.y, left, right)).collect();
            face
        };
        let overhang = unit.box_width.map_or(shape.overhang, |w| (right - left - w) / 2.);
        let (web_left, web_right) = (left + overhang, right - overhang);
        let mut faces = vec![lit(flat(DVec2::new(web_left, -depth), DVec2::new(web_right, -depth), body))];
        if plain {
            faces.push(lit(flat(DVec2::new(web_right, -depth), top(right), body)));
        } else {
            let root = top(web_right) - DVec2::Y * shape.root;
            let edge = top(right) - DVec2::Y * shape.edge;
            faces.push(lit(flat(DVec2::new(web_right, -depth), root, body)));
            faces.push(lit(flat(root, edge, material::CONCRETE)));
            faces.push(lit(flat(edge, top(right), material::CONCRETE)));
        }
        faces.extend(self.roadway(station, [left, right], crossfall, crown));
        if plain {
            faces.push(lit(flat(top(left), DVec2::new(web_left, -depth), body)));
        } else {
            let root = top(web_left) - DVec2::Y * shape.root;
            let edge = top(left) - DVec2::Y * shape.edge;
            faces.push(lit(flat(top(left), edge, material::CONCRETE)));
            faces.push(lit(flat(edge, root, material::CONCRETE)));
            faces.push(lit(flat(root, DVec2::new(web_left, -depth), body)));
        }
        faces
    }

    /// How far making the slab and its cantilevers a trapezium moves
    /// the surface: the corner where the slab meets the body, from the
    /// trapezium's side.
    fn plain_error(&self, unit: &Unit) -> f64 {
        let shape = self.plan.shape.value;
        let overhang = unit.box_width.map_or(shape.overhang, |w| {
            let ([left, right], _) = across(self.bridge, (unit.stations[0] + unit.stations[1]) / 2.);
            (right - left - w) / 2.
        });
        let side = DVec2::new(-overhang, -unit.depth.value);
        DVec2::new(-overhang, -shape.root).perp_dot(side).abs() / side.length()
    }

    /// The stations the deck has rings at: every section's, the ends,
    /// the joints between units and the ends of barriers, less those
    /// that lie within half the tolerance of straight between their
    /// neighbours, the deck's axis and both its edges alike.
    fn stations(&self) -> Vec<f64> {
        let bridge = self.bridge;
        let [from, to] = self.window;
        let mut fixed: Vec<f64> = self.plan.units.iter().flat_map(|u| u.stations).chain(self.plan.fills.iter().flat_map(|f| f.stations)).collect();
        fixed.extend(self.plan.barriers.iter().flat_map(|b| [b.line[0][0], b.line[b.line.len() - 1][0]]));
        fixed.extend([0.0, bridge.length, from, to]);
        fixed.retain(|&s| s >= from - 1e-6 && s <= to + 1e-6);
        let mut all: Vec<f64> = bridge.deck().map(|s| s.station).filter(|&s| s > from && s < to).chain(fixed.iter().copied()).collect();
        all.sort_by(f64::total_cmp);
        all.dedup_by(|b, a| *b - *a < 0.01);
        let points: Vec<[DVec3; 3]> = all
            .iter()
            .map(|&station| {
                let frame = bridge.frame(station);
                let ([left, right], crossfall) = across(bridge, station);
                [0.0, left, right].map(|x| frame.position + frame.right * x + frame.up * rise(crossfall, x))
            })
            .collect();
        let mut kept: Vec<bool> = all.iter().map(|s| fixed.iter().any(|f| (f - s).abs() < 0.01)).collect();
        fn keep(all: &[f64], points: &[[DVec3; 3]], tolerance: f64, from: usize, to: usize, kept: &mut [bool]) {
            let off = |n: usize| {
                let t = (all[n] - all[from]) / (all[to] - all[from]);
                (0..3).map(|k| points[n][k].distance(points[from][k].lerp(points[to][k], t))).fold(0.0, f64::max)
            };
            if let Some(worst) = (from + 1..to).max_by(|&m, &n| off(m).total_cmp(&off(n))).filter(|&n| off(n) > tolerance) {
                kept[worst] = true;
                keep(all, points, tolerance, from, worst, kept);
                keep(all, points, tolerance, worst, to, kept);
            }
        }
        let anchors: Vec<usize> = (0..all.len()).filter(|&n| kept[n]).collect();
        for pair in anchors.windows(2) {
            keep(&all, &points, self.tolerance / 2.0, pair[0], pair[1], &mut kept);
        }
        all.into_iter().zip(kept).filter(|(_, kept)| *kept).map(|(s, _)| s).collect()
    }

    fn superstructure(&mut self, stations: &[f64]) {
        let (bridge, plan) = (self.bridge, self.plan);
        let (_, crossfall) = across(bridge, bridge.length / 2.0);
        let (edges, _) = across(bridge, bridge.length / 2.0);
        // The crown is the roadway's rise from its edges to the axis.
        let crown = rise(crossfall, edges[0]).abs().max(rise(crossfall, edges[1]).abs()) > self.tolerance / 2.0;
        let [from, to] = self.window;
        for unit in &plan.units {
            let plain = self.plain_error(unit) <= self.tolerance / 2.0;
            let (low, high) = (unit.stations[0].max(from), unit.stations[1].min(to));
            if high - low < 0.01 {
                continue;
            }
            let places: Vec<Place> = stations
                .iter()
                .filter(|&&s| s >= low - 0.005 && s <= high + 0.005)
                .map(|&station| {
                    let (centre, _, right, up) = self.deck(station);
                    Place { centre, right, up, along: station, light: 1.0, faces: self.outline(station, unit, plain, crown) }
                })
                .collect();
            if places.len() < 2 {
                continue;
            }
            let reach = (high - low) / 2.0;
            // From just under the roadway on the axis every corner of
            // the slab and of the body is in sight.
            // Under the lowest corner of the roadway, which without the
            // crown's break is its chord.
            let ([left, right], crossfall) = across(bridge, (low + high) / 2.0);
            let lowest = rise(crossfall, left).min(rise(crossfall, right)).min(0.0);
            let hub = Some(DVec2::new(0.0, lowest - plan.shape.value.edge / 2.0));
            self.builder.end(&places[0], -1.0, reach, hub);
            self.builder.end(&places[places.len() - 1], 1.0, reach, hub);
            self.builder.sweep(&places, reach);
        }
    }

    fn barriers(&mut self, stations: &[f64]) {
        let plan = self.plan;
        for barrier in &plan.barriers {
            if self.left_out(barrier.height.max(barrier.foot)) {
                continue;
            }
            let (from, to) = (barrier.line[0][0].max(self.window[0]), barrier.line[barrier.line.len() - 1][0].min(self.window[1]));
            if to - from < 0.01 {
                continue;
            }
            // A box as wide as the barrier is half way up where the
            // slope of its faces is within the tolerance.
            let plain = (barrier.foot - barrier.top) / 4.0 <= self.tolerance / 2.0;
            let (foot, top) = if plain { ((barrier.foot + barrier.top) / 4.0, (barrier.foot + barrier.top) / 4.0) } else { (barrier.foot / 2.0, barrier.top / 2.0) };
            let id = barrier.material.id();
            let places: Vec<Place> = stations
                .iter()
                .filter(|&&s| s >= from - 0.005 && s <= to + 0.005)
                .map(|&station| {
                    let (centre, _, right, up) = self.deck(station);
                    let (_, crossfall) = across(self.bridge, station);
                    let offset = barrier_offset(barrier, station);
                    let h = barrier.height;
                    let faces = vec![
                        flat(DVec2::new(foot, 0.0), DVec2::new(top, h), id),
                        flat(DVec2::new(top, h), DVec2::new(-top, h), id),
                        flat(DVec2::new(-top, h), DVec2::new(-foot, 0.0), id),
                    ];
                    Place { centre: centre + right * offset + up * rise(crossfall, offset), right, up, along: station, light: 1.0, faces }
                })
                .collect();
            if places.len() < 2 {
                continue;
            }
            let reach = (to - from) / 2.0;
            self.builder.end(&places[0], -1.0, reach, None);
            self.builder.end(&places[places.len() - 1], 1.0, reach, None);
            self.builder.sweep(&places, reach);
        }
    }

    fn poles(&mut self) {
        let shape = self.plan.pole_shape.value;
        if self.left_out(shape.foot) {
            return;
        }
        let steel = material::GALVANIZED_STEEL;
        let plan = self.plan;
        let (window, length) = (self.window, self.bridge.length);
        for pole in plan.poles.iter().filter(|p| holds(window, length, p.station)) {
            let frame = self.bridge.frame(pole.station);
            let (_, crossfall) = across(self.bridge, pole.station);
            let foot = frame.position + frame.right * pole.foot + frame.up * rise(crossfall, pole.foot);
            // The shaft, to just under the top; the arm from there.
            let height = pole.top - rise(crossfall, pole.foot) - shape.arm;
            let (right, up) = axes(frame.up, frame.right);
            let count = sides(shape.foot / 2.0, self.tolerance);
            let ring = |above: f64, diameter: f64| Place {
                centre: foot + frame.up * above,
                right,
                up,
                along: above,
                light: 1.0,
                faces: vec![circle(diameter / 2.0, count, steel)],
            };
            let shaft = [ring(0.0, shape.foot), ring(height, shape.top)];
            self.builder.end(&shaft[1], 1.0, height / 2.0, None);
            self.builder.sweep(&shaft, height / 2.0);
            if self.left_out(shape.arm) {
                continue;
            }
            // The arm, level, from the shaft to its end; the lamp under
            // its last stretch.
            let reach = (pole.tip - pole.foot).abs();
            let way = frame.right * (pole.tip - pole.foot).signum();
            let (right, up) = axes(way, frame.up);
            let top = foot + frame.up * (height + shape.arm / 2.0);
            let arm_sides = sides(shape.arm / 2.0, self.tolerance);
            let arm: Vec<Place> = [0.0, reach]
                .iter()
                .map(|&out| Place { centre: top + way * out, right, up, along: height + out, light: 1.0, faces: vec![circle(shape.arm / 2.0, arm_sides, steel)] })
                .collect();
            self.builder.end(&arm[1], 1.0, reach / 2.0, None);
            self.builder.sweep(&arm, reach / 2.0);
            let [long, wide, deep] = shape.lamp;
            let lamp: Vec<Place> = [reach - long, reach]
                .iter()
                .map(|&out| Place {
                    centre: top + way * out,
                    right,
                    up,
                    along: height + out,
                    light: 1.0,
                    faces: rectangle(DVec2::new(-wide / 2.0, -shape.arm / 2.0 - deep), DVec2::new(wide / 2.0, -shape.arm / 2.0), steel),
                })
                .collect();
            self.builder.end(&lamp[0], -1.0, long / 2.0, None);
            self.builder.end(&lamp[1], 1.0, long / 2.0, None);
            self.builder.sweep(&lamp, long / 2.0);
        }
    }

    /// An upright prism of `faces`, given across the bridge's axis (x
    /// along it, y to its right) about `station` and `offset`, from
    /// `bottom` to `top` above the ellipsoid, with rings where the
    /// deck's shade changes and a lid if `lid`.
    fn upright(&mut self, station: f64, offset: f64, faces: &[Face], bottom: f64, top: f64, lid: bool) {
        let frame = self.bridge.frame(station);
        let deck = geodesy_height(frame.position);
        let ([left, right], _) = across(self.bridge, station);
        let (right_axis, up_axis) = axes(frame.up, frame.right);
        let half = (right - left) / 2.0;
        // Rings where the shade changes fastest, on the finest level
        // only, and only on an upright taller than the deck is wide:
        // under a lower deck the sky it sees changes little along it,
        // and what the deck hides of it is baked into its vertices
        // (`occlusion`).
        let mut heights = vec![bottom, top];
        if self.tolerance < 0.2 && top - bottom > right - left {
            heights.extend([2.0, 1.0, 0.5, 0.25].iter().map(|k| deck - k * half).filter(|&h| h > bottom + 0.5 && h < top - 0.1));
        }
        heights.sort_by(f64::total_cmp);
        let places: Vec<Place> = heights
            .iter()
            .map(|&height| Place {
                centre: frame.position + frame.right * offset + frame.up * (height - deck),
                right: right_axis,
                up: up_axis,
                along: height - bottom,
                light: sky(offset, deck - height, left, right),
                faces: faces.to_vec(),
            })
            .collect();
        let reach = (top - bottom) / 2.0;
        if lid {
            self.builder.end(&places[places.len() - 1], 1.0, reach, None);
        }
        self.builder.sweep(&places, reach);
    }

    fn piers(&mut self) {
        let shape = self.plan.shape.value;
        let plan = self.plan;
        let (window, length) = (self.window, self.bridge.length);
        for pier in plan.piers.iter().filter(|p| holds(window, length, p.station)) {
            let station = pier.station;
            let deck = geodesy_height(self.bridge.frame(station).position);
            let ([left, right], _) = across(self.bridge, station);
            // Up into the shallower of the girders that meet here.
            let depth = plan.units.iter().filter(|u| u.stations[0] <= station + 0.01 && u.stations[1] >= station - 0.01).map(|u| u.depth.value).fold(f64::INFINITY, f64::min);
            let soffit = deck - depth;
            let (web_left, web_right) = (left + shape.overhang, right - shape.overhang);
            let d = pier.diameter;
            let foot = pier.footing.map_or(pier.bottom, |f| f.top - 0.3).max(pier.bottom);
            if !self.left_out(d) {
                let offsets: Vec<f64> = match pier.columns {
                    1 => vec![(web_left + web_right) / 2.0],
                    n => (0..n).map(|k| web_left + (web_right - web_left) * (0.22 + 0.56 * k as f64 / (n - 1) as f64)).collect(),
                };
                let count = sides(d / 2.0, self.tolerance);
                let faces = if pier.steel_column {
                    rectangle(DVec2::splat(-d / 2.), DVec2::splat(d / 2.), material::PAINTED_STEEL)
                } else {
                    vec![circle(d / 2., count, material::CONCRETE)]
                };
                for &offset in &offsets {
                    self.upright(station, offset, &faces, foot, soffit + 0.1, false);
                }
                // A beam across their heads, under the soffit.
                let cap = pier.cap_depth.unwrap_or(0.8 * d);
                if (pier.columns > 1 || pier.cap_depth.is_some()) && !self.left_out(cap) {
                    let frame = self.bridge.frame(station);
                    let way = frame.right;
                    let (right_axis, up_axis) = axes(way, frame.up);
                    let low = soffit - cap;
                    let beam: Vec<Place> = pier.cap_across.unwrap_or([web_left + 0.3, web_right - 0.3])
                        .iter()
                        .map(|&offset| Place {
                            centre: frame.position + way * offset + frame.up * (low - deck),
                            right: right_axis,
                            up: up_axis,
                            along: offset,
                            light: sky(offset, deck - low, left, right),
                            faces: rectangle(DVec2::new(-0.6 * d, 0.0), DVec2::new(0.6 * d, cap + 0.1), if pier.steel_column { material::PAINTED_STEEL } else { material::CONCRETE }),
                        })
                        .collect();
                    let reach = (web_right - web_left) / 2.0;
                    self.builder.end(&beam[0], -1.0, reach, None);
                    self.builder.end(&beam[1], 1.0, reach, None);
                    self.builder.sweep(&beam, reach);
                }
            }
            if let Some(footing) = pier.footing.filter(|f| f.top > pier.bottom) {
                let size = DVec2::new(footing.along[1] - footing.along[0], footing.across[1] - footing.across[0]);
                if !self.left_out(size.x.max(size.y)) {
                    let centre = (footing.along[0] + footing.along[1]) / 2.0;
                    let low = DVec2::new(footing.along[0] - centre, footing.across[0]);
                    let faces = rectangle(low, low + size, material::CONCRETE);
                    self.upright(centre, 0.0, &faces, pier.bottom, footing.top, true);
                }
            }
        }
    }

    /// The embankments: the roadway's faces carried down each side at the
    /// fill's slope to `FILL_FOOT` below the ground beside, closed under it,
    /// of grassed earth. A walled ramp's sides are upright concrete walls
    /// to the same depth, without a parapet. The roadway is the deck's, lines
    /// and all; a walled ramp's is one face.
    fn fills(&mut self, stations: &[f64]) {
        let plan = self.plan;
        for fill in &plan.fills {
            let (from, to) = (fill.stations[0].max(self.window[0]), fill.stations[1].min(self.window[1]));
            if to - from < 0.01 {
                continue;
            }
            let slope = fill.slope.value;
            // A walled ramp no higher over the ground than the level
            // leaves out is left out, the road on the ground in its
            // place.
            let rise_over = |station: f64| {
                let deck = geodesy_height(self.bridge.frame(station).position);
                let beside = self.bridge.sections.iter().min_by(|a, b| (a.station - station).abs().total_cmp(&(b.station - station).abs())).and_then(|s| s.beside).map_or(deck - 1.0, |b| b.height);
                deck - beside
            };
            let highest = stations.iter().filter(|&&s| s >= from - 0.005 && s <= to + 0.005).map(|&s| rise_over(s)).fold(rise_over(from).max(rise_over(to)), f64::max);
            if fill.walled.is_some() && self.left_out(highest) {
                continue;
            }
            let surface = if plan.strips.iter().any(|s| s.concrete_road) { CONCRETE_ROAD } else { material::ROAD };
            let places: Vec<Place> = stations
                .iter()
                .filter(|&&s| s >= from - 0.005 && s <= to + 0.005)
                .map(|&station| {
                    let (centre, _, right_axis, up) = self.deck(station);
                    let ([left, right], crossfall) = across_plan(self.bridge, plan, station);
                    let deck = geodesy_height(self.bridge.frame(station).position);
                    let beside = self.bridge.sections.iter().min_by(|a, b| (a.station - station).abs().total_cmp(&(b.station - station).abs())).and_then(|s| s.beside).map_or(deck - 1.0, |b| b.height);
                    // A metre into the ground the page draws at its finest:
                    // the embankment's sides meet it, and a coarser level
                    // of the terrain, smoother, buries them.
                    let bottom = (beside - FILL_FOOT - deck).min(-0.5);
                    let top = |x: f64| DVec2::new(x, rise(crossfall, x));
                    let (r, l) = (top(right), top(left));
                    let faces = match fill.walled {
                        // Upright walls and the roadway between, one face,
                        // its lines painted on it. Nothing under them: they
                        // stand in the ground.
                        Some(_) => vec![
                            flat(DVec2::new(right, bottom), r, material::CONCRETE),
                            flat(r, l, surface),
                            flat(l, DVec2::new(left, bottom), material::CONCRETE),
                        ],
                        None => {
                            let toe_right = DVec2::new(right + slope * (r.y - bottom), bottom);
                            let toe_left = DVec2::new(left - slope * (l.y - bottom), bottom);
                            let mut faces = vec![flat(toe_left, toe_right, material::FILL), flat(toe_right, r, material::FILL)];
                            faces.extend(self.roadway(station, [left, right], crossfall, false));
                            faces.push(flat(l, toe_left, material::FILL));
                            faces
                        }
                    };
                    Place { centre, right: right_axis, up, along: station, light: 1.0, faces }
                })
                .collect();
            if places.len() < 2 {
                continue;
            }
            let reach = (to - from) / 2.0;
            self.builder.end(&places[0], -1.0, reach, None);
            self.builder.end(&places[places.len() - 1], 1.0, reach, None);
            self.builder.sweep(&places, reach);
        }
    }

    /// The abutments: a block under each end of the deck, as wide as
    /// it, from below the ground to just under the roadway; none where
    /// a walled ramp goes on, whose end closes the deck's.
    fn abutments(&mut self) {
        const LENGTH: f64 = 3.0;
        // At the ends of the structure: the deck's, or where it meets the
        // fill either side.
        let first = self.plan.units.iter().map(|u| u.stations[0]).fold(f64::INFINITY, f64::min);
        let last = self.plan.units.iter().map(|u| u.stations[1]).fold(f64::NEG_INFINITY, f64::max);
        for (station, bottom, sign) in [(first, self.plan.abutments[0], -1.0), (last, self.plan.abutments[1], 1.0)] {
            if !(self.window[0] - 1e-6..=self.window[1] + 1e-6).contains(&station) {
                continue;
            }
            // A walled ramp's end closes the deck's end: no abutment.
            if self.plan.fills.iter().any(|f| f.walled.is_some() && f.stations.iter().any(|s| (s - station).abs() < 0.01)) {
                continue;
            }
            let ([left, right], crossfall) = across(self.bridge, station);
            let deck = geodesy_height(self.bridge.frame(station).position);
            let top = deck + rise(crossfall, left).min(rise(crossfall, right)) - 0.1;
            // An abutment shows only between the deck and the ground in
            // front of it, `EMBED` above its bottom: left out where that
            // is thinner than the level leaves out. A deck that comes
            // down to the road at its end has its abutment in the
            // embankment.
            if self.left_out(top - (bottom + EMBED)) {
                continue;
            }
            // From just inside the deck's end to beyond it.
            let (from, to) = if sign < 0.0 { (-LENGTH, 0.5) } else { (-0.5, LENGTH) };
            let faces = rectangle(DVec2::new(from, left), DVec2::new(to, right), material::CONCRETE);
            self.upright(station, 0.0, &faces, bottom, top, false);
        }
    }
}

/// Whether a thing at a station is in the piece made of `window`: a
/// piece holds its first station and not its last, but for the deck's.
fn holds([from, to]: [f64; 2], length: f64, station: f64) -> bool {
    station >= from && (station < to || (to >= length && station <= to))
}

fn geodesy_height(position: DVec3) -> f64 {
    geodesy::from_ecef(position).height
}

/// The bridge's shape to within `tolerance` metres of its shape at the
/// finest tolerance, parts thinner than `index::left_out(tolerance)`
/// left out.
pub fn model(bridge: &Bridge, plan: &Plan, tolerance: f64) -> Model {
    model_part(bridge, plan, tolerance, [0.0, bridge.length])
}

/// As `model`, of the stations from `window[0]` to `window[1]` only: a
/// piece of a long deck, which is filed and drawn as a landmark of its
/// own. A piece holds the piers from its first station to just before
/// its last; its deck and barriers are closed where it is cut.
pub fn model_part(bridge: &Bridge, plan: &Plan, tolerance: f64, window: [f64; 2]) -> Model {
    let bridge = &eased(bridge, plan);
    let origin = bridge.frame((window[0] + window[1]) / 2.0).position;
    let mut maker = Maker {
        bridge,
        plan,
        tolerance,
        window,
        builder: Builder { origin, templates: Vec::new(), known: HashMap::new(), sweeps: Vec::new() },
    };
    let stations = maker.stations();
    maker.superstructure(&stations);
    maker.barriers(&stations);
    maker.piers();
    maker.abutments();
    maker.fills(&stations);
    maker.poles();
    let lines = plan
        .markings
        .iter()
        .map(|m| {
            let [cycle, stripe, phase] = m.dashes.unwrap_or([0.0; 3]);
            Line {
                offset: m.offset as f32,
                half_width: (m.width / 2.0) as f32,
                cycle: cycle as f32,
                stripe: stripe as f32,
                phase: phase as f32,
                color: match m.paint {
                    Paint::White => paint::WHITE,
                    Paint::Yellow => paint::YELLOW,
                    Paint::Rail => paint::RAIL,
                },
            }
        })
        .collect();
    Model {
        origin,
        tolerance: tolerance as f32,
        lines,
        templates: maker.builder.templates,
        sweeps: maker.builder.sweeps,
    }
    .rounded()
}

/// A box that holds the bridge at every level: its middle and three
/// half-axes, along the bridge, across it and up, from the finest
/// level's triangles.
pub fn bounds(bridge: &Bridge, finest: &mesh::Mesh) -> (DVec3, [DVec3; 3]) {
    let (from, to) = (bridge.frame(0.0), bridge.frame(bridge.length));
    let along = (to.position - from.position).normalize();
    let middle = bridge.frame(bridge.length / 2.0);
    let (right, up) = axes(along, middle.up);
    let axes = [along, right, up];
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for vertex in &finest.vertices {
        let p = vertex.position.as_dvec3();
        for n in 0..3 {
            let at = p.dot(axes[n]);
            (low[n], high[n]) = (low[n].min(at), high[n].max(at));
        }
    }
    let centre = finest.origin + (0..3).map(|n| axes[n] * (low[n] + high[n]) / 2.0).sum::<DVec3>();
    (centre, [0, 1, 2].map(|n| axes[n] * ((high[n] - low[n]) / 2.0 + 0.5)))
}

/// The lumens of each of the bridge's roadway lights, and their white:
/// rules. Caltrans asks a correlated colour temperature of 3,000 K for
/// roadway lighting (Traffic Operations Manual, chapter 205, part 1,
/// January 2025, section 2); the lumens are a rule for an LED head on a
/// pole of this height, no source having been read.
pub const ROADWAY_LUMENS: f32 = 12_000.0;
pub const ROADWAY_KELVIN: f32 = 3_000.0;

/// The bridge's lights: a roadway light under the end of each pole's
/// arm, where the lamp is drawn; and the navigation lights of 33 CFR
/// 118.65 for the channel, taken to be under its longest span: a range
/// of two green lights at the middle of the span, under each edge of
/// the deck, and a red light at each end of the two piers that bound
/// it, 2 m above the water the survey saw beside the deck (118.65(b):
/// "as low as practicable but not lower than 2 feet above navigable
/// high water"; the high water's height is not known, so 2 m is a rule).
pub fn lights(bridge: &Bridge, plan: &Plan) -> Vec<lights::Light> {
    let mut out = Vec::new();
    let shape = plan.pole_shape.value;
    for pole in &plan.poles {
        let frame = bridge.frame(pole.station);
        let (_, crossfall) = across(bridge, pole.station);
        let foot = frame.position + frame.right * pole.foot + frame.up * rise(crossfall, pole.foot);
        let height = pole.top - rise(crossfall, pole.foot) - shape.arm;
        let reach = (pole.tip - pole.foot).abs();
        let way = frame.right * (pole.tip - pole.foot).signum();
        let [long, _, deep] = shape.lamp;
        let at = foot + frame.up * (height - deep) + way * (reach - long / 2.0);
        out.push(lights::Light {
            what: "roadway".into(),
            at: at.to_array(),
            ground: false,
            mount: 0.0,
            facing: 0.0,
            fixture: lights::Fixture::Roadway { lumens: ROADWAY_LUMENS, kelvin: ROADWAY_KELVIN },
            phase: 0.0,
        });
    }
    // The channel: the longest span between two piers.
    let span = plan.piers.windows(2).max_by(|a, b| (a[1].station - a[0].station).total_cmp(&(b[1].station - b[0].station)));
    if let Some([before, after]) = span {
        let middle = 0.5 * (before.station + after.station);
        let frame = bridge.frame(middle);
        let ([left, right], _) = across(bridge, middle);
        let depth = plan.unit(middle).depth.value;
        for edge in [left, right] {
            let at = frame.position + frame.right * edge - frame.up * depth;
            out.push(lights::Light {
                what: "channel_centre".into(),
                at: at.to_array(),
                ground: false,
                mount: 0.0,
                facing: 0.0,
                fixture: lights::Fixture::Channel { green: true },
                phase: 0.0,
            });
        }
        for pier in [before, after] {
            let frame = bridge.frame(pier.station);
            let ([left, right], _) = across(bridge, pier.station);
            let water = pier.bottom + EMBED;
            let g = geodesy::from_ecef(frame.position);
            for (edge, side) in [(left, -1.0), (right, 1.0)] {
                let on = geodesy::from_ecef(frame.position + frame.right * edge);
                let at = geodesy::to_ecef(geodesy::Geodetic { height: water + 2.0, ..on });
                // Facing out along the channel, away from the bridge on
                // its own side: the bridge's right is the channel's
                // downstream or upstream.
                let out_way = frame.right * side;
                let north = DVec3::new(-g.lat.sin() * g.lon.cos(), -g.lat.sin() * g.lon.sin(), g.lat.cos());
                let east = DVec3::new(-g.lon.sin(), g.lon.cos(), 0.0);
                let facing = out_way.dot(east).atan2(out_way.dot(north)).to_degrees();
                out.push(lights::Light {
                    what: "channel_pier".into(),
                    at: at.to_array(),
                    ground: false,
                    mount: 0.0,
                    facing: facing as f32,
                    fixture: lights::Fixture::Channel { green: false },
                    phase: 0.0,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_are_shared_by_length() {
        assert_eq!(shared(70, &[873.3, 798.0]), [37, 33]);
        assert_eq!(shared(7, &[487.6]), [7]);
        assert_eq!(shared(3, &[100.0, 1.0, 100.0]), [1, 1, 1]);
        assert_eq!(equal(0.0, 90.0, 3), [30.0, 60.0]);
    }

    #[test]
    fn the_sky_under_a_deck() {
        // Beside the edge, half; far below, all; right under, none.
        assert!((sky(10.0, 1e-6, -10.0, 10.0) - 0.5).abs() < 1e-3);
        assert!(sky(0.0, 1e4, -10.0, 10.0) > 0.99);
        assert!(sky(0.0, 0.01, -10.0, 10.0) < 0.01);
        assert_eq!(sky(0.0, 0.0, -10.0, 10.0), 1.0);
        // As far below as the deck is wide to each side: 1 - sin 45.
        assert!((sky(0.0, 10.0, -10.0, 10.0) - (1.0 - 0.5f64.sqrt())).abs() < 1e-9);
    }

    #[test]
    fn round_things_get_the_sides_they_need() {
        assert_eq!(sides(0.125, 0.1), 5);
        assert_eq!(sides(0.125, 25.6), 3);
        assert_eq!(sides(1.7, 0.1), 16);
        assert!(sides(1.7, 1.6) < sides(1.7, 0.4));
    }

    #[test]
    fn a_line_keeps_the_points_it_needs() {
        let line: Vec<[f64; 2]> = (0..=10).map(|n| [n as f64, if n == 5 { 1.0 } else { 0.0 }]).collect();
        assert_eq!(simplified(&line, 0.5), [[0.0, 0.0], [4.0, 0.0], [5.0, 1.0], [6.0, 0.0], [10.0, 0.0]]);
        assert_eq!(simplified(&line, 2.0), [[0.0, 0.0], [10.0, 0.0]]);
        assert_eq!(interpolate(&line, 4.5), 0.5);
    }
}
