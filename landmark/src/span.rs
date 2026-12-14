//! Every bridge the map has, as mapped and measured: `<name>.spans.json`,
//! written by `surveyor spans` from OpenStreetMap, the built terrain,
//! the National Bridge Inventory and lidar where a survey has the place.
//! `crate::viaduct` makes a plan and a shape of each.
//!
//! The Dumbarton Bridge is measured section by section from twelve
//! returns a square metre (`crate::bridge`). The other eighteen thousand
//! bridge ways of the Bay Area mostly have nothing but the map: a line,
//! a class, perhaps lanes, a layer, sometimes a name. What a model of
//! one needs beyond that comes from four places, and each number here
//! says which:
//!
//! - **The map** (`ways`): where the deck runs in plan, what it carries
//!   and how wide that is by `road::rules`, and what runs under it
//!   (`crossings`).
//! - **The terrain as built** (`ground`, `End::Ground`, `Under::Ground`):
//!   the ground the page draws, at its finest level. A road the deck
//!   carries is drawn on that ground up to the deck's ends, so the deck
//!   must meet it there; a road the deck crosses is drawn on it under
//!   the deck, so the deck must clear it there. The terrain is bare
//!   earth (3DEP): under a bridge it has what the bridge crosses, and
//!   either side the embankments the approaches run on.
//! - **The inventory** (`inventory`): where a record of the National
//!   Bridge Inventory lies on the deck and agrees with it, its spans,
//!   lengths, widths, materials and clearances.
//! - **Lidar** (`surveyed`): where a survey's returns classified as
//!   bridge deck lie along the axis, the deck's height, to centimetres.
//!
//! # Frames
//!
//! As `crate::bridge`: positions in WGS 84 (ITRF2014, epoch 2010.0),
//! heights above its ellipsoid. `axis` is latitudes and longitudes of
//! the deck's middle in plan, degrees, straight between. A station is a
//! distance along it on the ellipsoid, m, from its first point; the deck
//! runs from station 0 to `length`, the last point. An offset is metres
//! to the right looking towards larger stations.
//!
//! # What a deck is
//!
//! A run of bridge ways of one layer joined end to end where no other
//! way meets them is one deck (`ways`, in order). A footway or cycleway
//! mapped beside a road on the same bridge is a strip of that road's
//! deck, not a deck of its own; two carriageways mapped as parallel
//! bridges so close that their widths by rule overlap are one deck with
//! a barrier between them, as the Dumbarton Bridge's are. Each way says
//! where it is across the deck (`Way::offset`).
//!
//! # The file
//!
//! JSON, a `Spans`, format 1. A reader refuses another.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::nbi;

pub const FORMAT: u32 = 1;

/// A way of the map the deck carries.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Way {
    pub id: i64,
    /// The tags that say what it is and how wide (`road::rules::describe`
    /// reads them), without `bridge`.
    pub tags: BTreeMap<String, String>,
    /// Its mean offset from the deck's axis, m.
    pub offset: f64,
    /// Which way its nodes run: 1 towards larger stations, -1 towards
    /// smaller.
    pub direction: i8,
    /// The stations it covers, m: within `Span::mapped`.
    pub stations: [f64; 2],
    /// The terrain's height under it, at its offset, at the deck's two
    /// ends, above the ellipsoid, m: what it meets there.
    pub ground: [f64; 2],
}

/// What the end of a deck meets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum End {
    /// The road on the ground, which is drawn up to here: the terrain's
    /// height at the end, on the axis, above the ellipsoid, m.
    Ground { height: f64 },
    /// Pavement surveyed at a tunnel mouth, below the surface terrain.
    Portal { height: f64 },
    /// Another deck, where a ramp leaves a viaduct in the air: that
    /// deck's id and its station there, on the line of its mapped
    /// bridge.
    Deck { span: i64, station: f64 },
}

/// What a deck passes over at a crossing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Under {
    /// Something drawn on the ground: the terrain's height where the
    /// two lines cross, above the ellipsoid, m.
    Ground { height: f64 },
    /// Another deck, lower: its id and its station at the crossing, on
    /// the line of its mapped bridge (from `mapped[0]` of its axis).
    Deck { span: i64, station: f64 },
}

/// A way that passes under the deck.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Crossing {
    /// Where the lines cross, m.
    pub station: f64,
    /// How much of the deck's length the way's width takes, either side
    /// of `station`, m: half its width over the sine of the angle.
    pub reach: f64,
    /// The way: its id, and what it is: a class of `road::Class`
    /// (`motorway`, `rail`) or of waterway (`river`, `stream`).
    pub way: i64,
    pub what: String,
    pub under: Under,
}

/// A road on the ground that joins a deck's approach at a junction, as
/// it runs away from it: a ramp, a frontage road, a cross street. Where
/// the approach stands above its ground, the branch comes down to the
/// ground too (`crate::grade`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Branch {
    /// Where it leaves the deck's axis, m.
    pub station: f64,
    /// Its first way, and what it is: a class of `road::Class` and its
    /// width by `road::rules`, m.
    pub way: i64,
    pub class: String,
    pub width: f64,
    /// Latitude and longitude of each point, degrees, from the junction
    /// on, straight on through later junctions as far as the surveyor's
    /// `BRANCH`.
    pub axis: Vec<[f64; 2]>,
}

/// A record of the inventory that is this deck's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Matched {
    /// Decoded; `items` is left empty.
    pub record: nbi::Record,
    /// How far its point (items 16 and 17) is from the axis, m.
    pub distance: f64,
    /// How it was told to be this deck's: the agreement of its length,
    /// width and route with the map's.
    pub why: String,
    /// Item 54B, the least clearance under it over what item 54A says,
    /// m; `None` where nothing passes under (coded N, or 0).
    pub under_clearance: Option<f64>,
    /// Item 54A: H a road, R a railway, N neither.
    pub under_reference: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Floor {
    pub width: f64,
    pub paved_width: f64,
    pub depth: f64,
    pub source: String,
}

/// Repeated bays from a published elevation, in this axis's stations.
/// Each end is a support or an abutment. Dimensions are metres.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GirderRun {
    pub stations: [f64; 2],
    pub bays: u32,
    #[serde(flatten)]
    pub section: GirderSection,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GirderSection {
    pub width: f64,
    /// Width of the box below its cantilevered slab, when drawn.
    pub box_width: Option<f64>,
    pub depth: f64,
    pub steel: bool,
    pub columns: u32,
    pub column_width: f64,
    pub steel_columns: bool,
    pub cap_depth: f64,
    /// Drawn limits across this carriageway of the shared portal cap.
    pub cap_across: Option<[f64; 2]>,
    /// Concrete pedestal width and top above the WGS 84 ellipsoid.
    pub pedestal: Option<[f64; 2]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Span {
    /// Its first way's id: unique in the file.
    pub id: i64,
    /// The first way's `name`, or its `ref`; empty without.
    pub name: String,
    pub ways: Vec<Way>,
    /// Its `layer` tag; 1 where it has none, as the map's convention
    /// has a bridge.
    pub layer: i8,
    /// `bridge:structure` or, where it says more than yes, `bridge`:
    /// `viaduct`, `beam`, `arch`, `suspension`.
    pub structure: Option<String>,
    /// Stations covered by a cable-supported deck. In these intervals
    /// only supports actually located by the survey are built.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suspended: Vec<[f64; 2]>,
    /// Stations of mapped structural supports inside those intervals.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supports: Vec<f64>,
    /// Bounds of a through truss whose piers have surveyed or published
    /// stations. A stacked upper floor has no separate pier inside the truss.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truss_range: Option<[f64; 2]>,
    /// Surveyed centre of a stacked truss relative to this road axis, right in metres.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub truss_offsets: Vec<[f64; 2]>,
    /// Latitude and longitude of each point of the axis, degrees: the
    /// road on the ground the deck's ends run on into, where one does,
    /// as far as `APPROACH` in the surveyor, straight on through
    /// junctions, then the mapped bridge, then the road on beyond it.
    pub axis: Vec<[f64; 2]>,
    /// The axis's length, m.
    pub length: f64,
    /// Where the bridge the map has begins and ends on the axis, m.
    pub mapped: [f64; 2],
    /// The ways on the ground the axis follows before and after the
    /// mapped bridge, nearest first: a deck carried on over them is
    /// theirs where it is.
    pub approaches: [Vec<i64>; 2],
    /// The `surface` tag of the first approach way at each end, empty
    /// where it has none; `None` where there is no approach. The deck
    /// carries the road's surface (`viaduct::concrete_road`).
    #[serde(default)]
    pub surfaces: [Option<String>; 2],
    /// The roads that join the approaches, by station.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub branches: Vec<Branch>,
    /// The other roads on the ground beside the axis, within the
    /// surveyor's `BESIDE` of it: each piece of a way near it, `station`
    /// where it comes nearest. The terrain under them stays as it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub beside: Vec<Branch>,
    /// What the mapped bridge's ends meet.
    pub ends: [End; 2],
    /// The terrain's height on the axis every `Spans::step` metres
    /// from station 0, and at `length`, above the ellipsoid, m.
    pub ground: Vec<f64>,
    /// By station.
    pub crossings: Vec<Crossing>,
    /// Station and height of the deck's surface on the axis, above the
    /// ellipsoid, m, every `Spans::step` metres where a survey's bridge
    /// deck returns had it. Empty where no survey reaches.
    pub surveyed: Vec<[f64; 2]>,
    /// Citation when these samples come from a published elevation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_source: Option<String>,
    /// Floor-beam envelope from a published double-deck cross section, metres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<Floor>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub girder_runs: Vec<GirderRun>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lamp_posts: Vec<crate::girder::Pole>,
    pub inventory: Option<Matched>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spans {
    pub format: u32,
    pub attribution: Vec<String>,
    /// Whose rules the roads were built to: `road::Jurisdiction`.
    pub jurisdiction: String,
    /// When the map was cut.
    pub snapshot: String,
    /// The inventory's year, and the survey searched, if any.
    pub inventory_year: u32,
    pub survey: Option<String>,
    /// The spacing of `Span::ground` and `Span::surveyed`, m.
    pub step: f64,
    /// By id.
    pub spans: Vec<Span>,
}

impl Spans {
    pub fn from_json(json: &str) -> Result<Spans, String> {
        let spans: Spans = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if spans.format != FORMAT {
            return Err(format!("spans format {}, not {FORMAT}", spans.format));
        }
        Ok(spans)
    }

    pub fn get(&self, id: i64) -> Option<&Span> {
        self.spans.binary_search_by_key(&id, |s| s.id).ok().map(|n| &self.spans[n])
    }
}

impl Span {
    /// The terrain's height on the axis at a station, straight between
    /// samples; the end samples beyond the ends.
    pub fn ground_at(&self, station: f64, step: f64) -> f64 {
        let last = self.ground.len() - 1;
        let at = (station / step).clamp(0.0, last as f64);
        let n = (at.floor() as usize).min(last.saturating_sub(1));
        if last == 0 {
            return self.ground[0];
        }
        // The last sample is at `length`, which may be less than a step on.
        let (a, b) = (n as f64 * step, if n + 1 == last { self.length } else { (n + 1) as f64 * step });
        let t = ((station - a) / (b - a).max(1e-9)).clamp(0.0, 1.0);
        self.ground[n] + (self.ground[n + 1] - self.ground[n]) * t
    }
}
