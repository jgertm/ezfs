//! An airport's plan and its generators: from the airport as measured
//! (`airport`) to what is drawn. Three steps, each a pure function:
//!
//! 1. `plan`: the description with what it leaves open filled by rules:
//!    which markings a runway has and where, where a holding line lies
//!    across its taxiway, what a building's walls are made of, where
//!    lights stand. `<name>.plan.json`. Every number says what it rests
//!    on, as a bridge's plan does (`girder::Basis`): `measured` in the
//!    lidar, from the `inventory` (the authority's record), or a
//!    `rule`, with the rule's source.
//! 2. `pavement`: the pavement and the paint on it, as flat shapes
//!    (`crate::pavement`), which `landmark_paving` lays on the ground
//!    as meshes, drawn with the airport's landmark.
//! 3. `model`: what stands on the ground, buildings and wind cones and
//!    the beacon, as a mesh at a tolerance (`mesh`).
//!
//! # The rules, and where they are from
//!
//! **AC 150/5340-1M** is FAA Advisory Circular 150/5340-1M, "Standards
//! for Airport Markings", 2019, with change 1. Its dimensions are in
//! feet; so are the constants below.
//!
//! - Which markings a runway end has: table 2-1, by the record's code
//!   for the end. `BSC` (visual): designator and centreline. `NPI`
//!   (non-precision): those and threshold stripes, and an aiming point
//!   on a runway of 4,200 ft or more. `PIR` (precision): all of them
//!   with side stripes. The touchdown zone markings of a precision
//!   runway are not generated.
//! - Threshold bar: 10 ft wide, its outer edge on the threshold, where
//!   more than 5 ft of pavement lies before the threshold: paragraphs
//!   2.5.5 (4) and 2.9, figure A-9.
//! - Threshold stripes: from 20 ft past the threshold, 150 ft long,
//!   5.75 ft wide and as far apart, the middle pair 11.5 ft apart, as
//!   many as fit with the outermost 4 ft or more from the edge:
//!   paragraph 2.5.5 and table 2-2 (four on 60 ft, six on 75, eight on
//!   100, twelve on 150).
//! - Designator: 60 ft tall, beginning 20 ft past the threshold, or 40
//!   ft past the threshold stripes; the centreline begins 40 ft past
//!   it: figures A-2 and A-3. Characters are 20 ft wide with strokes 5
//!   ft wide, and 10 ft where they lie across the runway, two numerals
//!   15 ft apart, a `1` 7 ft wide, a `4` 25, a `7` 23; a letter is
//!   below its number, 20 ft from it: figure A-6 and painting note 2.
//!   Where that would come within 2 ft of the edge, the numerals go 10
//!   ft apart and then the whole is made smaller: painting note 3.
//!   **The outlines of the characters are this generator's own**, made
//!   to those proportions; the figure's are not machine-readable.
//! - Centreline: stripes of 120 ft and gaps of 80; 36 in wide on a
//!   precision runway, 18 on a non-precision, 12 on a visual one; what
//!   does not fit is taken out of the stripes and gaps about the
//!   middle, all alike, none below two thirds: paragraph 2.4.5.
//! - Aiming point: two bars from 1,020 ft past the threshold, 150 ft
//!   long (100 on a runway under 4,200 ft), 30 ft wide and 72 apart on
//!   150 ft of width, in proportion on less: paragraph 2.6.5 and
//!   painting note 5.
//! - Side stripes: 36 in wide on runways of 100 ft or more, 18 in on
//!   narrower ones, their outer edges on the pavement's: paragraph
//!   2.8.5. Painted on a precision runway, and wherever the lidar has
//!   paint along both edges.
//! - Chevrons, yellow, on pavement before a threshold bar that is as
//!   wide as the runway: 3 ft wide, at 45 degrees, pointing at the
//!   runway, 100 ft apart from 50 ft before the threshold, or 50 ft
//!   apart on runways of 75 ft or less: paragraph 2.10 and figure A-9.
//!   The circular lets width and spacing be "reduced by two-thirds" on
//!   such runways; the 50 ft is what the lidar has at Palo Alto, where
//!   the stripes are of full width. Where the lidar has short pieces
//!   of paint on the runway's line before the threshold, the chevrons
//!   are put there instead: measured. By the rule, only as many as lie
//!   whole on the pad, 2 m clear of its end.
//! - Taxiway centreline: yellow, 6 in wide, along the mapped line:
//!   paragraph 4.2.5.
//! - Holding position, pattern A: across the taxiway at the mapped
//!   place, two solid lines on the side away from the runway and two
//!   broken ones towards it, lines and spaces each 12 in where there
//!   is a control tower and 6 in where there is none, the dashes 3 ft
//!   long and as far apart, one of them on the centreline: paragraph
//!   3.3.4 and figure A-13.
//!
//!
//! **Stands** have the lines that lead aircraft to them, after ICAO Annex
//! 14, volume I, 5.2.13, and the sizes of the Malaysian authority's CAGM
//! 1403, "Apron Markings and Signs", issue 2, chapter 5, which the FAA's
//! circular does not give:
//! <https://caam.gov.my/wp-content/uploads/2025/02/CAGM-1403-Apron-Markings-and-Signs-ISS02_REV00.pdf>
//!
//! - Lead-in line: yellow, 15 cm wide, along the mapped line.
//! - Stop line: 1.0 m long and as wide, from the line's end to the pilot's
//!   side, the left: 5.3.1.
//! - Stand identification: yellow characters 1.0 m tall on a black
//!   rectangle 1.5 m tall, 15 cm wider at each end: 5.4.1. It is 30 cm to
//!   the left of the line "a short distance" after its beginning, 3 m by
//!   this generator's choice. Its characters are the designators', and
//!   letters made like them.
//!
//! **Lights** are placed after FAA AC 150/5340-30J, "Design and
//! Installation Details for Airport Visual Aids" (2018), for the kinds
//! of light the record names, and drawn at night (`lights`, README
//! "Lights"). Every place is a rule from the circular; no survey of the
//! fixtures was had.
//! - Runway edge lights (paragraph 2.3.1.2): uniformly spaced no more
//!   than 200 ft apart from the runway's ends, in pairs square across
//!   it, 2 ft outside the edge of the runway's pavement, which the
//!   circular recommends on a runway not used by jets (10 ft on one
//!   that is). White, and yellow towards the instrument approach's
//!   threshold in the caution zone, the last 2,000 ft or half of the
//!   runway for an aircraft landing there (2.3.1.1).
//! - Threshold and runway end lights (2.3.2.2): on a line square to the
//!   runway 10 ft before the threshold (2 to 10 allowed), in two
//!   groups, the outermost light of each in line with the edge lights
//!   and the others 10 ft apart inwards; three to a group on a visual
//!   runway, four on a non-precision instrument one. Green towards the
//!   approach, red towards the runway (2.3.2.1).
//! - Runway end identifier lights (figure A-79): in line with the
//!   threshold lights, 40 ft outside each edge, aimed 15 degrees outward
//!   from the runway's line and 10 up.
//! - PAPI (7.5.4): on the left unless the record says right; the box
//!   nearest the runway 50 ft outside its edge, the others 25 ft (20 to
//!   30) beyond; at D1 = TCH cot(θ) from the threshold, θ the lowest
//!   on-course signal; each box aimed above or below the glide path by
//!   tables 7-2 (four boxes: 30, 10, -10, -30 minutes of arc from the
//!   nearest; θ the third) and 7-3 (two boxes: 15 and -15; θ the
//!   farther).
//! - Taxiway edge lights (2.5): blue, in pairs across each mapped
//!   taxiway whose width the lidar has, 2 ft outside its pavement's
//!   edges, uniformly spaced no more than 200 ft apart along each
//!   straight piece of its line (table 2-1), and none where the
//!   pavement goes on, at a junction or an apron. Whether the airport
//!   has them is not in the record: a rule, since a lit runway's
//!   taxiways usually are.
//! - The beacon, where the map has it, at the top of what the lidar
//!   saw there.
//! - Masts of floodlights over the airliners' stands (`masts`), of the
//!   light ICAO Annex 14, volume I, section 5.3 recommends: those the
//!   map has, and beside the head of each stand that none of them lights.
//!
//! **Buildings.** Walls stand on the mapped outline from `EMBED` below
//! the ground the lidar has around them to the eave the lidar has, and
//! the roof is the shape the lidar's returns fit (`airport::RoofKind`):
//! level, sloping, gabled or arched. Where none fits, the building is
//! its outline up to one height with a level roof, the height nine
//! tenths of its roof are below; a finer roof is drawn only where a
//! shape fits. A building whose outline is not nearly a rectangle gets
//! a level roof too, half way between its eave and its top.
//! A large building of several roofs is drawn as them, one standing on
//! another (`airport::Terrace`).
//! A hangar is taken to be painted metal with a metal roof, a terminal
//! ribbed panels and glass with a grey membrane roof, anything else
//! concrete with a dark one: rules, with no source but that they are
//! common.

use std::collections::HashMap;

use glam::{DVec2, DVec3, Vec3};
use serde::{Deserialize, Serialize};

use crate::airport::{Airport, Building, Line, RoofKind, Runway};
use crate::faa::FOOT;
use crate::basis::{Basis, Sourced};
use crate::mesh::EMBED;
use crate::index::left_out;
use crate::mesh::{self, Model, Ring, Sweep, Template, TemplateVertex, material};
use crate::pavement::{self, Area, Mark, Pavement};

pub const FORMAT: u32 = 1;

const AC: &str = "FAA AC 150/5340-1M";
const LIGHTING: &str = "FAA AC 150/5340-30J";

fn rule<T>(value: T, source: &str) -> Sourced<T> {
    Sourced { value, basis: Basis::Rule, source: source.into() }
}

fn measured<T>(value: T, source: &str) -> Sourced<T> {
    Sourced { value, basis: Basis::Measured, source: source.into() }
}

fn inventory<T>(value: T, source: &str) -> Sourced<T> {
    Sourced { value, basis: Basis::Inventory, source: source.into() }
}

/// A stripe along a runway: from one station to another, between two
/// offsets, in the frame of the runway end it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bar {
    pub stations: [f64; 2],
    pub offsets: [f64; 2],
}

/// The markings of one runway end, in its own frame: stations from the
/// end of the runway along it, offsets to the right for an aircraft
/// landing there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EndPlan {
    pub id: String,
    /// Which of table 2-1's columns the end is marked by: `visual`,
    /// `non-precision` or `precision`.
    pub category: Sourced<String>,
    /// The station of the landing threshold.
    pub threshold: Sourced<f64>,
    pub threshold_bar: Option<Sourced<Bar>>,
    pub threshold_stripes: Option<Sourced<Vec<Bar>>>,
    /// The characters, the box each is drawn in, and how much smaller
    /// than figure A-6 they are: 1 for full size.
    pub designator: Sourced<Vec<(char, Bar)>>,
    pub designator_scale: f64,
    pub aiming_point: Option<Sourced<Vec<Bar>>>,
    /// The stations of the chevrons' points, before the threshold, and
    /// how wide their stripes are, m.
    pub chevrons: Option<Sourced<Vec<f64>>>,
    pub chevron_width: f64,
    /// Where the centreline's first stripe begins.
    pub centreline_from: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunwayPlan {
    pub id: String,
    /// The width the markings are laid out on, m.
    pub width: Sourced<f64>,
    pub ends: [EndPlan; 2],
    /// The centreline's stripes, as stations from the first end, and
    /// its width, m.
    pub centreline: Sourced<Vec<[f64; 2]>>,
    pub centreline_width: Sourced<f64>,
    /// The width of the side stripes, m, if it has them.
    pub side_stripes: Option<Sourced<f64>>,
    /// Where the pavement on the runway's line begins and ends, as
    /// stations from the first end.
    pub pavement: Sourced<[f64; 2]>,
}

/// A holding position's lines across its taxiway.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HoldPlan {
    /// The mapped place, plan coordinates, and the unit vector along
    /// the taxiway there towards the runway.
    pub xy: [f64; 2],
    pub towards_runway: [f64; 2],
    /// How far the pavement reaches to the left and right of the
    /// taxiway's line there, looking at the runway, m.
    pub reach: Sourced<[f64; 2]>,
    /// The width of each line and space, m.
    pub line: Sourced<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Covered {
    /// The OpenStreetMap way, or the multipolygon relation (`relation`).
    pub way: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub relation: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BuildingPlan {
    /// The OpenStreetMap way, or the multipolygon relation (`relation`).
    pub way: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub relation: bool,
    pub kind: String,
    /// Heights above the ellipsoid, m: the ground beside it, its eave
    /// and its highest line.
    pub ground: Sourced<f64>,
    pub eave: Sourced<f64>,
    pub top: Sourced<f64>,
    pub roof: Sourced<RoofKind>,
    /// What the walls and the roof are made of: `mesh::material`.
    pub walls: Sourced<u8>,
    pub roofing: Sourced<u8>,
    /// Whether it is drawn as the rectangle that holds its outline:
    /// when the outline fills nine tenths of it.
    pub rectangular: bool,
    /// The cab of a control tower, which stands out from its shaft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cab: Option<CabPlan>,
}

/// The top of a control tower: from `bottom` it widens for a storey, has
/// a closed storey, and has its glass up to `top`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CabPlan {
    pub xy: [f64; 2],
    pub radius: Sourced<f64>,
    pub bottom: Sourced<f64>,
    pub top: Sourced<f64>,
}

/// A thing on a pole: a wind cone, the beacon or an apron's floodlights.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PolePlan {
    /// `windsock`, `beacon` or `floodlight`.
    pub kind: String,
    pub xy: [f64; 2],
    pub ground: Sourced<f64>,
    pub top: Sourced<f64>,
    /// The pole's radius, m.
    pub radius: Sourced<f64>,
}

/// A light placed by rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LightPlan {
    /// `runway_edge`, `threshold`, `runway_end_identifier`,
    /// `glide_slope_indicator`, `taxiway_edge`, `beacon`, `floodlight`.
    pub kind: String,
    /// The runway or runway end it belongs to.
    pub runway: Option<String>,
    pub xy: [f64; 2],
    /// Which way its axis points in the plan, degrees clockwise from
    /// the plan's north.
    pub facing: f64,
    /// How high the middle of what shines is above the ground, m; or,
    /// for a light on something the lidar measured, its height above
    /// the ellipsoid.
    pub mount: f64,
    pub height: Option<f64>,
    pub fixture: lights::Fixture,
    pub colour: String,
    pub source: String,
}

/// The marks of every stand, m.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StandMarks {
    /// The width of the lead-in line and of the stop line.
    pub line: Sourced<f64>,
    /// The length of the stop line.
    pub stop: Sourced<f64>,
    /// The height of the characters and of the black behind them.
    pub name: Sourced<[f64; 2]>,
    /// How far along the lead-in line they begin.
    pub from: Sourced<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub format: u32,
    pub name: String,
    pub attribution: Vec<String>,
    /// The surface of the pavement: `pavement::kind`.
    pub surface: Sourced<u8>,
    pub runways: Vec<RunwayPlan>,
    /// The width of the taxiways' centrelines, m.
    pub taxiway_line: Sourced<f64>,
    pub holds: Vec<HoldPlan>,
    /// The marks of the stands whose lead-in lines are mapped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stands: Option<StandMarks>,
    pub buildings: Vec<BuildingPlan>,
    /// Mapped parts of the buildings drawn by their surveyed roofs: not
    /// drawn, here or among the region's buildings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub covered: Vec<Covered>,
    pub poles: Vec<PolePlan>,
    pub lights: Vec<LightPlan>,
    /// What a source says the airport has and nothing is made of, with
    /// why: a segmented circle no source places, fences, tie-downs.
    pub not_made: Vec<String>,
}

impl Plan {
    pub fn from_json(json: &str) -> Result<Plan, String> {
        let plan: Plan = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if plan.format != FORMAT {
            return Err(format!("airport plan format {}, not {FORMAT}", plan.format));
        }
        Ok(plan)
    }
}

/// How many threshold stripes go either side of the centreline of a
/// runway `width` wide, and the offsets of each one's edges, m: the
/// pattern of paragraph 2.5.5.
pub fn threshold_stripes(width: f64) -> Vec<[f64; 2]> {
    let (stripe, clear) = (5.75 * FOOT, 4.0 * FOOT);
    let pattern = (0..).map(|n| stripe * (1.0 + 2.0 * n as f64)).map(|inner| [inner, inner + stripe]);
    // A standard width has the table's number.
    let standard = [(60.0, 2), (75.0, 3), (100.0, 4), (150.0, 6), (200.0, 8)].into_iter().find(|(feet, _)| (width - feet * FOOT).abs() < 0.05);
    match standard {
        Some((_, count)) => pattern.take(count).collect(),
        // Any other, as many as stay 4 ft from the edge, and no further
        // out than on a runway of 200 ft: 92 ft.
        None => pattern.take_while(|s| s[1] <= (width / 2.0 - clear).min(92.0 * FOOT) + 1e-9).collect(),
    }
}

/// The centreline's stripes between two stations: paragraph 2.4.5.
pub fn centreline(from: f64, to: f64) -> Vec<[f64; 2]> {
    let (stripe, gap) = (120.0 * FOOT, 80.0 * FOOT);
    let length = to - from;
    if length < stripe {
        return Vec::new();
    }
    // As many stripes as the pattern would have, or one more, so that
    // what does not fit is taken out and nothing is stretched.
    let count = ((length + gap) / (stripe + gap) - 1e-9).ceil() as usize;
    let excess = count as f64 * stripe + (count - 1) as f64 * gap - length;
    // The stripes about the middle that are shortened, with the gaps
    // either side of each: the fewest that need not lose a third.
    let mut shortened = 2 - count % 2;
    let scale = loop {
        let gaps = if shortened >= count { count - 1 } else { shortened + 1 };
        let pattern = shortened as f64 * stripe + gaps as f64 * gap;
        let scale = (pattern - excess) / pattern;
        if scale >= 2.0 / 3.0 || shortened >= count {
            break scale;
        }
        shortened += 2;
    };
    if scale < 2.0 / 3.0 {
        // Too short even with every stripe and gap at its least: one
        // stripe fewer, as they are, in the middle.
        let fewer = count - 1;
        let pattern = fewer as f64 * stripe + (fewer - 1) as f64 * gap;
        let first = from + (length - pattern) / 2.0;
        return (0..fewer).map(|n| first + n as f64 * (stripe + gap)).map(|at| [at, at + stripe]).collect();
    }
    let first = (count - shortened.min(count)) / 2;
    let short = |n: usize| n >= first && n < first + shortened;
    let mut at = from;
    (0..count)
        .map(|n| {
            let length = if short(n) { stripe * scale } else { stripe };
            let out = [at, at + length];
            // The gap after it is short if either stripe beside it is.
            at += length + if short(n) || short(n + 1) { gap * scale } else { gap };
            out
        })
        .collect()
}

/// A character of a designator as quadrilaterals in feet, in a box
/// `width` wide and 60 tall (63 for a 6 or a 9), its foot at 0: the
/// proportions of figure A-6, the outlines this generator's own.
pub fn character(c: char) -> Option<(f64, Vec<[[f64; 2]; 4]>)> {
    // An upright stroke 5 ft wide, a stroke across 10 ft tall.
    let v = |x: f64, from: f64, to: f64| [[x, from], [x + 5.0, from], [x + 5.0, to], [x, to]];
    let h = |y: f64, from: f64, to: f64| [[from, y], [to, y], [to, y + 10.0], [from, y + 10.0]];
    // A slanting stroke, 5 ft wide across the runway, from foot to head.
    let d = |foot: [f64; 2], head: [f64; 2]| [foot, [foot[0] + 5.0, foot[1]], [head[0] + 5.0, head[1]], head];
    Some(match c {
        '0' => (20.0, vec![v(0.0, 0.0, 60.0), v(15.0, 0.0, 60.0), h(0.0, 5.0, 15.0), h(50.0, 5.0, 15.0)]),
        // Its flag tells a lone 1 from the centreline.
        '1' => (7.0, vec![v(2.0, 0.0, 60.0), [[0.0, 44.0], [2.0, 47.0], [2.0, 60.0], [0.0, 53.0]]]),
        '2' => (20.0, vec![h(50.0, 0.0, 20.0), v(15.0, 36.0, 50.0), d([0.0, 10.0], [15.0, 36.0]), h(0.0, 0.0, 20.0)]),
        '3' => (20.0, vec![h(50.0, 0.0, 20.0), d([6.0, 34.0], [15.0, 50.0]), h(26.0, 6.0, 20.0), v(15.0, 10.0, 26.0), h(0.0, 0.0, 20.0), v(0.0, 10.0, 17.0)]),
        '4' => (25.0, vec![v(15.0, 0.0, 60.0), h(15.0, 0.0, 25.0), d([0.0, 25.0], [10.0, 60.0])]),
        '5' => (20.0, vec![h(50.0, 0.0, 20.0), v(0.0, 36.0, 50.0), h(26.0, 0.0, 20.0), v(15.0, 10.0, 26.0), h(0.0, 0.0, 20.0), v(0.0, 10.0, 17.0)]),
        '6' => (20.0, vec![v(0.0, 0.0, 60.0), h(0.0, 5.0, 20.0), v(15.0, 10.0, 26.0), h(26.0, 5.0, 20.0), h(50.0, 5.0, 20.0), v(15.0, 50.0, 63.0)]),
        '7' => (23.0, vec![h(50.0, 0.0, 23.0), d([5.0, 0.0], [18.0, 50.0])]),
        '8' => (20.0, vec![v(0.0, 0.0, 60.0), v(15.0, 0.0, 60.0), h(0.0, 5.0, 15.0), h(25.0, 5.0, 15.0), h(50.0, 5.0, 15.0)]),
        '9' => (20.0, vec![v(15.0, 3.0, 63.0), h(53.0, 0.0, 15.0), v(0.0, 37.0, 53.0), h(27.0, 0.0, 15.0), h(3.0, 0.0, 15.0), v(0.0, 0.0, 13.0)]),
        'A' => (20.0, vec![v(0.0, 0.0, 60.0), v(15.0, 0.0, 60.0), h(20.0, 5.0, 15.0), h(50.0, 5.0, 15.0)]),
        'B' => (20.0, vec![v(0.0, 0.0, 60.0), v(15.0, 5.0, 28.0), v(15.0, 32.0, 55.0), h(0.0, 5.0, 15.0), h(25.0, 5.0, 15.0), h(50.0, 5.0, 15.0)]),
        'D' => (20.0, vec![v(0.0, 0.0, 60.0), v(15.0, 5.0, 55.0), h(0.0, 5.0, 15.0), h(50.0, 5.0, 15.0)]),
        'E' => (20.0, vec![v(0.0, 0.0, 60.0), h(0.0, 5.0, 20.0), h(25.0, 5.0, 17.0), h(50.0, 5.0, 20.0)]),
        'F' => (20.0, vec![v(0.0, 0.0, 60.0), h(25.0, 5.0, 17.0), h(50.0, 5.0, 20.0)]),
        'G' => (20.0, vec![v(0.0, 0.0, 60.0), h(0.0, 5.0, 20.0), v(15.0, 10.0, 25.0), h(25.0, 10.0, 20.0), h(50.0, 5.0, 20.0)]),
        'S' => (20.0, vec![h(50.0, 0.0, 20.0), v(0.0, 35.0, 50.0), h(25.0, 0.0, 20.0), v(15.0, 10.0, 25.0), h(0.0, 0.0, 20.0)]),
        '-' => (12.0, vec![h(25.0, 0.0, 12.0)]),
        'L' => (20.0, vec![v(0.0, 0.0, 60.0), h(0.0, 5.0, 20.0)]),
        'C' => (20.0, vec![v(0.0, 0.0, 60.0), h(0.0, 5.0, 20.0), h(50.0, 5.0, 20.0), v(15.0, 10.0, 17.0), v(15.0, 43.0, 50.0)]),
        'R' => (20.0, vec![v(0.0, 0.0, 60.0), h(50.0, 5.0, 20.0), v(15.0, 36.0, 50.0), h(26.0, 5.0, 20.0), d([15.0, 0.0], [10.0, 26.0])]),
        _ => return None,
    })
}

/// The boxes of a designator's characters on a runway `width` wide,
/// its foot at station `from`, and its scale: painting notes 2 and 3.
fn designator(id: &str, width: f64, from: f64) -> Result<(Vec<(char, Bar)>, f64), String> {
    let numerals: Vec<char> = id.trim_start_matches('0').chars().filter(char::is_ascii_digit).collect();
    let letter = id.chars().find(|c| c.is_ascii_alphabetic());
    let wide = |c: char| character(c).map(|(w, _)| w * FOOT).ok_or(format!("runway {id}: no character {c}"));
    let widths = numerals.iter().map(|&c| wide(c)).collect::<Result<Vec<f64>, String>>()?;
    if numerals.is_empty() {
        return Err(format!("runway {id}: no number"));
    }
    let across = |spacing: f64, scale: f64| (widths.iter().sum::<f64>() + spacing * (numerals.len() - 1) as f64) * scale;
    let room = width - 2.0 * 2.0 * FOOT;
    let (spacing, scale) = if across(15.0 * FOOT, 1.0) <= room {
        (15.0 * FOOT, 1.0)
    } else if across(10.0 * FOOT, 1.0) <= room {
        (10.0 * FOOT, 1.0)
    } else {
        (10.0 * FOOT, room / across(10.0 * FOOT, 1.0))
    };
    let tall = 60.0 * FOOT * scale;
    let mut boxes = Vec::new();
    // A letter is nearest the threshold, its number 20 ft beyond.
    let mut foot = from;
    if let Some(letter) = letter {
        let w = wide(letter)? * scale;
        boxes.push((letter, Bar { stations: [foot, foot + tall], offsets: [-w / 2.0, w / 2.0] }));
        foot += tall + 20.0 * FOOT;
    }
    let mut left = -across(spacing, scale) / 2.0;
    for (&c, w) in numerals.iter().zip(&widths) {
        boxes.push((c, Bar { stations: [foot, foot + tall], offsets: [left, left + w * scale] }));
        left += (w + spacing) * scale;
    }
    Ok((boxes, scale))
}

fn end_plan(runway: &Runway, n: usize, width: f64) -> Result<EndPlan, String> {
    let end = &runway.ends[n];
    let record = "the record's marking code";
    let category = match end.markings.as_str() {
        "PIR" => "precision",
        "NPI" => "non-precision",
        // Basic, non-standard or none: what a paved runway has at least.
        _ => "visual",
    };
    let length = runway.line().length;
    let threshold = end.displaced;
    // The pavement on the line, seen from this end.
    let survey = runway.surveyed.as_ref();
    let before = survey.map(|s| if n == 0 { -s.pavement[0] } else { s.pavement[1] - length });
    let stations = |s: f64| if n == 0 { s } else { length - s };
    let half = width / 2.0;

    let bar = before.filter(|b| *b + threshold > 5.0 * FOOT).map(|_| {
        rule(Bar { stations: [threshold, threshold + 10.0 * FOOT], offsets: [-half, half] }, &format!("{AC}, 2.5.5 (4) and figure A-9: pavement before the threshold"))
    });
    let stripes = (category != "visual").then(|| {
        let from = threshold + 20.0 * FOOT;
        let bars = threshold_stripes(width)
            .into_iter()
            .flat_map(|s| [[-s[1], -s[0]], s])
            .map(|offsets| Bar { stations: [from, from + 150.0 * FOOT], offsets })
            .collect();
        rule(bars, &format!("{AC}, 2.5.5 and table 2-2"))
    });
    let designator_from = threshold + if stripes.is_some() { 210.0 * FOOT } else { 20.0 * FOOT };
    let (boxes, scale) = designator(&end.id, width, designator_from)?;
    let designator_to = boxes.iter().map(|(_, b)| b.stations[1]).fold(0.0, f64::max);
    let aiming = (category == "precision" || (category == "non-precision" && length >= 4200.0 * FOOT)).then(|| {
        let share = (width / (150.0 * FOOT)).min(1.0);
        let (inner, wide) = (36.0 * FOOT * share, 30.0 * FOOT * share);
        let from = threshold + 1020.0 * FOOT;
        let to = from + if length >= 4200.0 * FOOT { 150.0 } else { 100.0 } * FOOT;
        rule(
            vec![Bar { stations: [from, to], offsets: [-inner - wide, -inner] }, Bar { stations: [from, to], offsets: [inner, inner + wide] }],
            &format!("{AC}, 2.6.5 and painting note 5"),
        )
    });
    // Chevrons, where the pavement before the bar is a blast pad or a
    // stopway: as wide as the runway for 15 m at least.
    let pad = before.filter(|b| *b >= 15.0 && bar.is_some()).filter(|_| {
        survey.is_some_and(|s| {
            let on_pad: Vec<_> = s.sections.iter().filter(|x| stations(x.station) < -5.0).collect();
            !on_pad.is_empty() && on_pad.iter().filter(|x| x.left.zip(x.right).is_some_and(|(l, r)| r - l > 0.8 * width)).count() * 2 >= on_pad.len()
        })
    });
    let narrow = width <= 75.0 * FOOT + 1e-6;
    let chevrons = pad.map(|before| {
        // Paint the lidar has on the line before the threshold.
        let on_pad: Vec<[f64; 2]> = survey.map(|s| s.paint.iter().copied().filter(|p| stations((p[0] + p[1]) / 2.0) < threshold - 5.0).collect()).unwrap_or_default();
        let mut seen: Vec<f64> = on_pad.iter().map(|p| stations((p[0] + p[1]) / 2.0)).collect();
        seen.sort_by(|a, b| b.total_cmp(a));
        let spacing = if narrow { 50.0 } else { 100.0 } * FOOT;
        // The pieces that follow one another at the rule's spacing,
        // from the one nearest the threshold: other paint on the line
        // is something else.
        let mut chain: Vec<f64> = seen.first().copied().into_iter().collect();
        while let Some(next) = seen.iter().copied().filter(|at| (chain[chain.len() - 1] - spacing - at).abs() < 3.0).min_by(|a, b| (chain[chain.len() - 1] - spacing - a).abs().total_cmp(&(chain[chain.len() - 1] - spacing - b).abs())) {
            chain.push(next);
        }
        // A chevron's point is a few metres of paint on the line; a
        // longer stretch is something else, a taxiway's line along it.
        if chain.len() >= 2 && on_pad.iter().all(|p| p[1] - p[0] < 5.0) {
            measured(chain, "paint on the runway's line before the threshold, in the lidar, at the rule's spacing")
        } else {
            // Whole on the pad: an arm runs back from the point by half
            // the runway's width and its stripe's width across it.
            let back = half + 3.0 * FOOT * std::f64::consts::SQRT_2;
            let points = (0..).map(|n| threshold - 50.0 * FOOT - n as f64 * spacing).take_while(|at| *at - back > -before + 2.0).collect();
            rule(points, &format!("{AC}, 2.10 and figure A-9"))
        }
    });
    Ok(EndPlan {
        id: end.id.clone(),
        category: inventory(category.into(), record),
        threshold: inventory(threshold, "the record's displaced threshold"),
        threshold_bar: bar,
        threshold_stripes: stripes,
        designator: rule(boxes, &format!("{AC}, 2.3, figures A-2, A-3 and A-6; the characters' outlines are the generator's")),
        designator_scale: scale,
        aiming_point: aiming,
        chevrons,
        chevron_width: 3.0 * FOOT,
        centreline_from: designator_to + 40.0 * FOOT,
    })
}

/// How far the pavement reaches from `from` along `step`, m, up to `limit`.
fn reach(airport: &Airport, from: DVec2, step: DVec2, limit: f64) -> f64 {
    let paved = |p: DVec2| airport.pavement.iter().any(|area| area.contains(p));
    let mut d = 0.0;
    while d < limit && paved(from + step * (d + 0.25)) {
        d += 0.25;
    }
    d
}

/// The plan's azimuth of a direction, degrees clockwise from north.
fn azimuth(d: DVec2) -> f64 {
    d.x.atan2(d.y).to_degrees()
}

/// How high above the ground the middle of each kind of fixture is, m:
/// rules within the circular's limits. Elevated edge and threshold
/// lights may be 14 to 30 in high (figure A-109); a PAPI's beams are
/// about 2 ft up; a REIL at most 34 in (AC 150/5345-51B 3.6 f).
const EDGE_MOUNT: f64 = 0.35;
const PAPI_MOUNT: f64 = 0.6;
const REIL_MOUNT: f64 = 0.8;

// FAA AC 150/5340-30J figure A-16, radius and maximum arc in feet.
fn taxi_light_spacing(radius: f64) -> f64 {
    let table = [
        (15., 20.),
        (25., 27.),
        (50., 35.),
        (75., 40.),
        (100., 50.),
        (150., 55.),
        (200., 60.),
        (250., 70.),
        (300., 80.),
        (400., 95.),
        (500., 110.),
        (600., 130.),
        (700., 145.),
        (800., 165.),
        (900., 185.),
        (1000., 200.),
    ];
    let radius = radius / FOOT;
    for pair in table.windows(2) {
        let [(a, x), (b, y)] = [pair[0], pair[1]];
        if radius <= b {
            return FOOT * (x + (y - x) * ((radius - a) / (b - a)).max(0.));
        }
    }
    200. * FOOT
}

/// The steady bars of the FAA approach light systems. The fixtures
/// available in the simulator give their colours and night switching.
/// JO 6850.2C, chapter 2, figures 2-1, 2-3 and 2-4.
fn approach(end: &crate::airport::RunwayEnd, from_end: crate::airport::Line, threshold: f64, half_width: f64) -> Vec<LightPlan> {
    let Some(system @ ("ALSF2" | "MALSR" | "MALSF")) = end.approach_lights.as_deref() else { return Vec::new() };
    let mut bars = Vec::new();
    let outward = azimuth(-from_end.along);
    let mut lamp = |feet_before: f64, feet_right: f64, colour: &str| {
        let (fixture, facing) = match colour {
            "red" => (lights::Fixture::Threshold, azimuth(from_end.along)),
            "green" => (lights::Fixture::Threshold, outward),
            _ => (lights::Fixture::RunwayEdge { yellow_ahead: false }, outward),
        };
        bars.push(LightPlan {
            kind: "approach".into(), runway: Some(end.id.clone()),
            xy: from_end.at(threshold-feet_before*FOOT, feet_right*FOOT).to_array(),
            facing, mount: 0., height: Some(end.height + EDGE_MOUNT), fixture, colour: colour.into(),
            source: format!("FAA JO 6850.2C chapter 2, {system}; level installation at threshold elevation"),
        });
    };
    if system == "ALSF2" {
        for station in 1..=24 {
            let feet = f64::from(station)*100.;
            for i in -2..=2 { lamp(feet, f64::from(i)*40.5/12., "white"); }
            for side in [-1.,1.] {
                if station == 10 {
                    for i in 0..8 { lamp(feet, side*(15.+5.*f64::from(i)), "white"); }
                }
                if station <= 9 {
                    for i in 0..3 { lamp(feet, side*(35.+5.*f64::from(i)), "red"); }
                }
                if station == 5 {
                    for i in 0..4 { lamp(feet, side*(12.5+5.*f64::from(i)), "white"); }
                }
            }
        }
        let outer = ((half_width/FOOT+45.)/5.).round() as i32;
        for i in -outer..=outer { lamp(10., f64::from(i)*5., "green"); }
    } else {
        for station in 1..=7 {
            let feet = f64::from(station)*200.;
            for i in -2..=2 {
                let offset = f64::from(i)*2.5;
                lamp(feet, offset, "white");
                if station == 5 {
                    for side in [-1.,1.] { lamp(feet, side*28.+offset, "white"); }
                }
            }
        }
        let count = (half_width * 2. / (10.*FOOT)).round() as i32 + 3;
        for i in 0..count { lamp(10., (f64::from(i)-f64::from(count-1)/2.)*10., "green"); }
    }
    bars
}

fn lights(airport: &Airport, runways: &[RunwayPlan], masts: &[Mast]) -> Vec<LightPlan> {
    let mut approach_lights = Vec::new();
    let mut out = Vec::new();
    let mut light = |kind: &str, runway: Option<&str>, xy: DVec2, facing: f64, mount: f64, fixture: lights::Fixture, colour: &str, source: String| {
        out.push(LightPlan { kind: kind.into(), runway: runway.map(String::from), xy: xy.to_array(), facing, mount, height: None, fixture, colour: colour.into(), source });
    };
    let rule = |paragraph: &str| format!("{LIGHTING} {paragraph}: rule");
    for (runway, plan) in airport.runways.iter().zip(runways) {
        let line = runway.line();
        let half = plan.width.value / 2.0;
        // The edge lights' line: 2 ft outside the pavement.
        let edge = half + 2.0 * FOOT;
        if runway.edge_lights.is_some() {
            // No more than 200 ft apart, the same on both sides.
            let spaces = (line.length / (200.0 * FOOT)).ceil();
            let caution = (2000.0 * FOOT).min(line.length / 2.0);
            for n in 0..=spaces as usize {
                let station = line.length * n as f64 / spaces;
                // The caution zone of an aircraft landing at the end it
                // faces: the last of the runway from that end.
                let towards_start = plan.ends[0].category.value != "visual" && station > line.length - caution && station < line.length;
                let towards_end = plan.ends[1].category.value != "visual" && station < caution && station > 0.0;
                for side in [-1.0, 1.0] {
                    let (yellow, facing, colour) = match (towards_start, towards_end) {
                        (true, _) => (true, azimuth(-line.along), "white, yellow towards the start's threshold"),
                        (_, true) => (true, azimuth(line.along), "white, yellow towards the end's threshold"),
                        _ => (false, azimuth(line.along), "white"),
                    };
                    light("runway_edge", Some(&runway.id), line.at(station, side * edge), facing, EDGE_MOUNT, lights::Fixture::RunwayEdge { yellow_ahead: yellow }, colour, rule("2.3.1"));
                }
            }
            // Threshold and end lights: three a group on a visual
            // runway, four on an instrument one, the outermost in line
            // with the edge lights.
            for (n, end) in runway.ends.iter().enumerate() {
                let from_end = if n == 0 { line } else { line.reversed() };
                let count = if plan.ends[n].category.value == "visual" { 3 } else { 4 };
                let outward = azimuth(-from_end.along);
                for k in 0..count {
                    for side in [-1.0, 1.0] {
                        let offset = side * (edge - k as f64 * 10.0 * FOOT);
                        let xy = from_end.at(plan.ends[n].threshold.value - 10.0 * FOOT, offset);
                        light("threshold", Some(&end.id), xy, outward, EDGE_MOUNT, lights::Fixture::Threshold, "green towards the approach, red towards the runway", rule("2.3.2"));
                    }
                }
            }
        }
        for (n, end) in runway.ends.iter().enumerate() {
            let from_end = if n == 0 { line } else { line.reversed() };
            let threshold = plan.ends[n].threshold.value;
            approach_lights.extend(approach(end, from_end, threshold, half));
            if end.end_identifier_lights {
                for side in [-1.0, 1.0] {
                    // Aimed down the approach, 15 degrees outward: away
                    // from the runway's line on its own side.
                    let outward = -from_end.along;
                    let away = from_end.right * side;
                    let aim = (outward * 15f64.to_radians().cos() + away * 15f64.to_radians().sin()).normalize();
                    let xy = from_end.at(threshold - 10.0 * FOOT, side * (half + 40.0 * FOOT));
                    light("runway_end_identifier", Some(&end.id), xy, azimuth(aim), REIL_MOUNT, lights::Fixture::Reil, "white, flashing", format!("{LIGHTING} figure A-79: rule"));
                }
            }
            if let (Some(code), Some(angle), Some(height)) = (&end.glide_slope_indicator, end.glide_angle, end.threshold_crossing_height) {
                // FAA JO 6850.2C, appendix E, figures E-1 and E-3 and
                // paragraphs 5, 7 and 8: the VASI bars are along the
                // runway. The crossing height locates their midpoint.
                if matches!(code.as_str(), "V2L" | "V2R") {
                    let middle = threshold + height / angle.to_radians().tan();
                    let side = if code.ends_with('R') { 1. } else { -1. };
                    for (distance, aim) in [(-350. * FOOT, angle - 0.5), (350. * FOOT, angle)] {
                        let xy = from_end.at(middle + distance, side * (half + 50. * FOOT));
                        light(
                            "glide_slope_indicator",
                            Some(&end.id),
                            xy,
                            azimuth(-from_end.along),
                            PAPI_MOUNT,
                            lights::Fixture::Papi { aim: aim as f32 },
                            "white above the path, red below",
                            "two-bar VASI, FAA JO 6850.2C appendix E; angles and midpoint from NASR".into(),
                        );
                    }
                    continue;
                }
                let boxes = code.chars().find_map(|c| c.to_digit(10)).unwrap_or(2) as usize;
                // Aims from the box nearest the runway, minutes of arc
                // about the glide path, and which is the lowest
                // on-course signal: tables 7-2 and 7-3.
                let (aims, lowest): (&[f64], usize) = if boxes == 4 { (&[30.0, 10.0, -10.0, -30.0], 2) } else { (&[15.0, -15.0], 1) };
                let theta = angle + aims[lowest] / 60.0;
                let station = threshold + height / theta.to_radians().tan();
                let side = if code.ends_with('R') { 1.0 } else { -1.0 };
                for (k, aim) in aims.iter().enumerate() {
                    let offset = side * (half + 50.0 * FOOT + k as f64 * 25.0 * FOOT);
                    let fixture = lights::Fixture::Papi { aim: (angle + aim / 60.0) as f32 };
                    light("glide_slope_indicator", Some(&end.id), from_end.at(station, offset), azimuth(-from_end.along), PAPI_MOUNT, fixture, "white above the path, red below", format!("the record's angle and crossing height; {LIGHTING} 7.5.4: rule"));
                }
            }
        }
    }
    // Taxiway edge lights along each taxiway whose width is known.
    let paved = |p: DVec2| airport.pavement.iter().any(|area| area.contains(p));
    let on_runway = |p: DVec2| {
        airport.runways.iter().zip(runways).any(|(r, plan)| {
            let (station, offset) = r.line().of(p);
            station > -60.0 && station < r.line().length + 60.0 && offset.abs() < plan.width.value / 2.0 + 15.0
        })
    };
    // Where a light could go along each edge, in order; whether each is
    // off the pavement and clear of the runways is worked out on every
    // core, and the lights placed in that order after.
    let mut candidates: Vec<(DVec2, f64, i64)> = Vec::new();
    for taxiway in airport.taxiways.iter().filter(|t| t.kind == crate::airport::TaxiwayKind::Taxiway) {
        let (Some(width), offset) = (taxiway.width, taxiway.offset.unwrap_or(0.0)) else {
            continue;
        };
        let edge = width / 2.0 + 2.0 * FOOT;
        let points: Vec<_> = taxiway.line.iter().copied().map(DVec2::from_array).collect();
        // Space by distance travelled, independent of how densely OSM
        // samples a curve. The tangent turns through ds/r radians; use
        // the table's tighter spacing on a bend than on a straight.
        let mut lengths = vec![0.0; points.len()];
        let mut intervals = vec![0.0; points.len()];
        for (i, w) in points.windows(2).enumerate() {
            let d = w[1] - w[0];
            let length = d.length();
            let radius = if i == 0 || length == 0.0 {
                f64::INFINITY
            } else {
                let previous = w[0] - points[i - 1];
                (length + previous.length()) / (2.0 * previous.angle_to(d).abs())
            };
            let spacing = taxi_light_spacing((radius - edge).max(0.0));
            intervals[i + 1] = intervals[i] + length / spacing;
            lengths[i + 1] = lengths[i] + length;
        }
        let Some(&total) = intervals.last() else { continue };
        if total <= 0.0 {
            continue;
        }
        let way_length = *lengths.last().unwrap();
        let straight_min = if way_length > 50. * FOOT && way_length <= 200. * FOOT { 2 } else { 1 };
        let count = (total.ceil() as usize).max(straight_min);
        for n in 0..=count {
            let position = total * n as f64 / count as f64;
            let i = intervals.partition_point(|&s| s <= position).saturating_sub(1).min(points.len() - 2);
            let length = lengths[i + 1] - lengths[i];
            if length <= 0.0 {
                continue;
            }
            let along = (points[i + 1] - points[i]) / length;
            let right = DVec2::new(along.y, -along.x);
            let at = points[i].lerp(points[i + 1], (position - intervals[i]) / (intervals[i + 1] - intervals[i])) + right * offset;
            for side in [-1.0, 1.0] {
                candidates.push((at + right * side * edge, azimuth(along), taxiway.way));
            }
        }
    }
    let open = laps::parallel::map(&candidates, |_, (xy, ..)| !paved(*xy) && !on_runway(*xy));
    // The lights placed so far, by the metre square they are in: one
    // within a metre is in that square or the next.
    let mut placed = std::collections::HashMap::<(i64, i64), Vec<DVec2>>::new();
    for (&(xy, facing, way), open) in candidates.iter().zip(open) {
        let cell = (xy.x.floor() as i64, xy.y.floor() as i64);
        // Adjoining map ways can share an end. One fixture there.
        let taken = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (cell.0 + dx, cell.1 + dy))).any(|c| placed.get(&c).is_some_and(|near| near.iter().any(|p| p.distance_squared(xy) < 1.0)));
        if !open || taken {
            continue;
        }
        placed.entry(cell).or_default().push(xy);
        light(
            "taxiway_edge",
            None,
            xy,
            facing,
            EDGE_MOUNT,
            lights::Fixture::TaxiwayEdge,
            "blue",
            format!("{LIGHTING} 2.5 and table 2-1, along OpenStreetMap way {way}: rule"),
        );
    }
    for object in airport.objects.iter().filter(|o| o.kind == "beacon") {
        let Some(xy) = object.xy else { continue };
        let source = airport.lights.iter().find(|l| l.kind == "beacon").map_or_else(|| object.source.clone(), |l| l.source.clone());
        out.push(LightPlan {
            kind: "beacon".into(),
            runway: None,
            xy,
            facing: 0.0,
            mount: 0.0,
            height: object.top,
            fixture: lights::Fixture::Beacon,
            colour: "white and green, alternating".into(),
            source: format!("{source}; at the surveyed top"),
        });
    }
    for mast in masts {
        out.push(LightPlan {
            kind: "floodlight".into(),
            runway: None,
            xy: mast.xy.to_array(),
            facing: 0.0,
            mount: mast.top - mast.ground,
            height: Some(mast.top),
            fixture: lights::Fixture::Floodlight { lumens: MAST_LUMENS, kelvin: MAST_KELVIN },
            colour: "white".into(),
            source: mast.source.clone(),
        });
    }
    out.extend(approach_lights);
    out
}

/// A mast of floodlights over an apron: where, and the ground and the
/// lamps' heights above the ellipsoid.
struct Mast {
    xy: DVec2,
    ground: f64,
    top: f64,
    mapped: bool,
    source: String,
}

/// A mast's height above the apron, m, where the lidar has none, and
/// what its lamps send down in all: choices, which light an airliner's
/// stand as ICAO Annex 14, volume I, section 5.3, "Apron floodlighting",
/// recommends: 20 lx on average on the ground, no part under a quarter
/// of that (`assets/airports:floodlights_test`).
const MAST_HEIGHT: f64 = 25.0;
const MAST_LUMENS: f32 = 260_000.0;
/// The white of its LED lamps, K: a choice.
const MAST_KELVIN: f32 = 5000.0;

/// The shortest lead-in line of an airliner's stand, m: a choice. A
/// CRJ-700 is 32 m long, a light aircraft 8.
const AIRLINER_LEAD: f64 = 15.0;
/// How far back of a lead-in line's end the middle of the airliner is,
/// and how far from there a mast may be for the stand to be lit, m:
/// choices.
const STAND_MIDDLE: f64 = 18.0;
const STAND_LIT: f64 = 38.0;
/// Where a mast may stand, ahead of the end of the lead-in line and
/// beside it, the first choice first, m: beside the nose there is room
/// between two wings of code letter C, 36 m across. The others are for a
/// stand with no room there.
const MAST_PLACES: [[f64; 2]; 12] =
    [[0.0, 18.0], [6.0, 18.0], [12.0, 18.0], [0.0, 14.0], [6.0, 14.0], [12.0, 14.0], [20.0, 10.0], [0.0, 23.0], [10.0, 23.0], [20.0, 18.0], [-8.0, 23.0], [0.0, 30.0]];
/// A mast's least distances from another, from any lead-in line, from a
/// taxiway's middle, from a wall and from a jet bridge, 4 m across, m:
/// choices.
const MASTS_APART: f64 = 25.0;
const MAST_CLEAR: f64 = 13.0;
const MAST_OFF_TAXIWAY: f64 = 25.0;
const MAST_OFF_WALL: f64 = 2.0;
const MAST_OFF_BRIDGE: f64 = 6.0;
/// How far the end of a jet bridge's mapped line may be from the stop of
/// the aircraft that it is drawn at, m: as `SERVED` of
/// landmark/airliners/bridges.rs has it for the door.
const BRIDGE_SERVES: f64 = 24.0;

/// How far a point is from a line of points, m.
fn from_line(p: DVec2, line: &[[f64; 2]]) -> f64 {
    line.windows(2)
        .map(|w| {
            let (a, d) = (DVec2::from_array(w[0]), DVec2::from_array(w[1]) - DVec2::from_array(w[0]));
            p.distance(a + d * ((p - a).dot(d) / d.length_squared().max(1e-12)).clamp(0.0, 1.0))
        })
        .fold(f64::INFINITY, f64::min)
}

/// The masts of floodlights: those the map has; and at the heads of
/// airliners' stands that none of them lights, one beside the nose,
/// clear of what moves there.
fn masts(airport: &Airport) -> Vec<Mast> {
    let mut masts: Vec<Mast> = airport
        .objects
        .iter()
        .filter(|o| o.kind == "floodlight")
        .filter_map(|o| {
            let (xy, ground) = (DVec2::from_array(o.xy?), o.ground.unwrap_or(airport.elevation));
            // A pole can fall between two pulses of the lidar.
            let seen = o.top.filter(|top| (10.0..50.0).contains(&(top - ground)));
            Some(Mast { xy, ground, top: seen.unwrap_or(ground + MAST_HEIGHT), mapped: true, source: format!("{}; height {}", o.source, if seen.is_some() { "of the highest return" } else { "by rule" }) })
        })
        .collect();
    let walls: Vec<Vec<[f64; 2]>> = airport.buildings.iter().map(|b| b.outline.iter().chain(b.outline.first()).copied().collect()).collect();
    let wall = |p: DVec2| walls.iter().map(|w| from_line(p, w)).fold(f64::INFINITY, f64::min);
    // Where each jet bridge may be: as mapped, and swung to the nearest stop.
    let bridges: Vec<Vec<[f64; 2]>> = airport
        .jet_bridges
        .iter()
        .flat_map(|line| {
            let ends = [line[0], line[line.len() - 1]];
            let stops = airport.stands.iter().filter_map(|s| s.line.last().copied());
            let far = |a: [f64; 2], b: [f64; 2]| DVec2::from_array(a).distance(DVec2::from_array(b));
            let swung = stops
                .flat_map(|stop| [(ends[1], ends[0], stop), (ends[0], ends[1], stop)])
                .min_by(|a, b| far(a.0, a.2).total_cmp(&far(b.0, b.2)))
                .filter(|&(end, _, stop)| far(end, stop) <= BRIDGE_SERVES)
                .map(|(_, foot, stop)| vec![foot, stop]);
            std::iter::once(line.clone()).chain(swung)
        })
        .collect();
    let clear = |p: DVec2| {
        !airport.buildings.iter().any(|b| crate::airport::inside(&b.outline, p))
            && wall(p) >= MAST_OFF_WALL
            && bridges.iter().all(|line| from_line(p, line) >= MAST_OFF_BRIDGE)
            && airport.stands.iter().all(|s| from_line(p, &s.line) >= MAST_CLEAR)
            && airport.taxiways.iter().all(|t| from_line(p, &t.line) >= MAST_OFF_TAXIWAY)
    };
    for stand in &airport.stands {
        let line: Vec<DVec2> = stand.line.iter().copied().map(DVec2::from_array).collect();
        if line.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>() < AIRLINER_LEAD {
            continue;
        }
        let nose = line[line.len() - 1];
        let from = line.iter().rev().find(|p| p.distance(nose) > 8.0).copied().unwrap_or(line[0]);
        let Some(ahead) = (nose - from).try_normalize() else { continue };
        let middle = nose - ahead * STAND_MIDDLE;
        if masts.iter().any(|m| m.xy.distance(middle) < STAND_LIT) {
            continue;
        }
        // On the right first: an airliner's jet bridge is on its left.
        let place = MAST_PLACES
            .iter()
            .flat_map(|&[by, beside]| [-beside, beside].map(|left| nose + ahead * by + ahead.perp() * left))
            .find(|&p| clear(p) && masts.iter().all(|m| m.xy.distance(p) >= MASTS_APART));
        let Some(xy) = place else { continue };
        let ground = stand.ground[1].or(stand.ground[0]).unwrap_or(airport.elevation);
        masts.push(Mast { xy, ground, top: ground + MAST_HEIGHT, mapped: false, source: "beside the head of an airliner's stand: rule".into() });
    }
    masts
}

pub fn plan(airport: &Airport) -> Result<Plan, String> {
    let runways = airport
        .runways
        .iter()
        .map(|runway| {
            // Intensity distinguishes the dark strip at San Carlos, while
            // the published operational width includes its pale margins.
            let width = inventory(runway.width, "the FAA runway record's width");
            let ends = [end_plan(runway, 0, width.value)?, end_plan(runway, 1, width.value)?];
            let length = runway.line().length;
            let precision = ends.iter().any(|e| e.category.value == "precision");
            let instrument = ends.iter().any(|e| e.category.value != "visual");
            let line_width = if precision { 36.0 } else if instrument { 18.0 } else { 12.0 } / 12.0 * FOOT;
            let painted = runway.surveyed.as_ref().is_some_and(|s| s.edge_paint > 0.5);
            let side_width = if width.value >= 100.0 * FOOT { 36.0 } else { 18.0 } / 12.0 * FOOT;
            Ok(RunwayPlan {
                id: runway.id.clone(),
                centreline: rule(centreline(ends[0].centreline_from, length - ends[1].centreline_from), &format!("{AC}, 2.4.5")),
                centreline_width: rule(line_width, &format!("{AC}, 2.4.5 (2)")),
                side_stripes: if precision {
                    Some(rule(side_width, &format!("{AC}, table 2-1 and 2.8.5")))
                } else if painted {
                    Some(Sourced { value: side_width, basis: Basis::Measured, source: format!("paint along both edges in the lidar; its width from {AC}, 2.8.5") })
                } else {
                    None
                },
                pavement: match &runway.surveyed {
                    Some(s) => measured(s.pavement, "the pavement on the runway's line in the lidar"),
                    None => inventory([0.0, length], "the record's length"),
                },
                width,
                ends,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    let tower = airport.faa.tower.is_some();
    // Each hold's reach to the pavement's edges is hundreds of tests
    // against the whole pavement: on every core, in their order.
    let holds = laps::parallel::map(&airport.holding_positions, |_, hold| {
        let taxiway = &airport.taxiways[hold.taxiway?];
        let runway = airport.runways.get(hold.runway?)?.line();
        let p = DVec2::from_array(hold.xy);
        // The taxiway's direction where the hold is.
        let along = taxiway
            .line
            .windows(2)
            .map(|w| (DVec2::from_array(w[0]), DVec2::from_array(w[1])))
            .min_by(|a, b| {
                let off = |(a, b): &(DVec2, DVec2)| {
                    let t = ((p - *a).dot(*b - *a) / (*b - *a).length_squared().max(1e-12)).clamp(0.0, 1.0);
                    p.distance(a.lerp(*b, t))
                };
                off(a).total_cmp(&off(b))
            })
            .map(|(a, b)| (b - a).normalize())?;
        // Towards the runway's line.
        let (_, offset) = runway.of(p);
        let to_runway = -runway.right * offset.signum();
        let towards = if along.dot(to_runway) >= 0.0 { along } else { -along };
        let left = DVec2::new(-towards.y, towards.x);
        Some(HoldPlan {
            xy: hold.xy,
            towards_runway: towards.to_array(),
            reach: measured([reach(airport, p, left, 40.0), reach(airport, p, -left, 40.0)], "the pavement's edges in the lidar"),
            line: if tower {
                Sourced { value: FOOT, basis: Basis::Rule, source: format!("{AC}, 3.3.4.1; the record has a control tower") }
            } else {
                Sourced { value: 0.5 * FOOT, basis: Basis::Rule, source: format!("{AC}, 3.3.4.1; the record has no control tower") }
            },
        })
    })
    .into_iter()
    .flatten()
    .collect();

    // A mapped part most of whose corners are in a building of surveyed
    // roofs: the survey has it already, unless the part stands above them
    // all by more than a storey, as a control tower does.
    let covered = |b: &Building| {
        b.part_base.is_some()
            && airport.buildings.iter().filter(|whole| !whole.terraces.is_empty() && whole.part_base.is_none()).any(|whole| {
                let highest = whole.terraces.iter().map(|t| t.top).fold(f64::MIN, f64::max);
                let above = b.mapped_height.zip(whole.ground).is_some_and(|(height, ground)| ground + height > highest + TERMINAL_STOREY);
                !above && 2 * b.outline.iter().filter(|p| crate::airport::inside(&whole.outline, DVec2::from_array(**p))).count() > b.outline.len()
            })
    };
    let buildings = airport
        .buildings
        .iter()
        .filter(|b| !covered(b))
        .filter_map(|b| {
            let cab = b.crown.map(|crown| CabPlan {
                xy: crown.centre,
                radius: measured(crown.radius, "the disc of the area of the returns at the tower's top"),
                bottom: rule(crown.top - 3.0 * CAB_STOREY, "the glass, a closed storey and a storey that widens, below the roof"),
                top: measured(crown.top, "the median of the returns at the tower's top"),
            });
            if let (Some(base), Some(height)) = (b.part_base, b.mapped_height) {
                if height <= base { return None; }
                let site = b.ground.or_else(|| airport.buildings.iter()
                    .filter(|p| p.part_base.is_none() && crate::airport::inside(&p.outline, DVec2::from_array(b.centre)))
                    .find_map(|p| p.ground))?;
                let source = "OpenStreetMap building part above the lidar ground at its building";
                return Some(BuildingPlan {
                    cab,
                    way: b.way, relation: b.relation, kind: b.kind.clone(), ground: inventory(site + base, source),
                    eave: inventory(site + height, source), top: inventory(site + height, source),
                    roof: rule(RoofKind::Flat, "the mapped part has one height"),
                    walls: rule(material::CONCRETE, "unclassified airport building walls"),
                    roofing: rule(material::ROOFING, "unclassified airport roofing"),
                    rectangular: false,
                });
            }
            let (roof, ground) = (b.roof.as_ref()?, b.ground?);
            let lidar = if b.unclassified_roof { "single non-ground returns inside the inset mapped outline" } else { "returns classified as building inside the mapped outline" };
            let hangar = b.kind == "hangar";
            let terminal = b.kind == "terminal";
            let filled = crate::airport::area(&b.outline) / (4.0 * b.half[0] * b.half[1]);
            // A roof that fits no shape is drawn level, at the height
            // nine tenths of it are below: of the 2 m squares its
            // heights are kept in, the ninth decile. A tower's cab is
            // then as high as it is, without the aerials on it, and a
            // building of several heights is as tall as its tall part.
            let level = roof.heights.as_ref().filter(|_| roof.kind == RoofKind::Other).and_then(|h| {
                let mut squares: Vec<f64> = h.heights.iter().flatten().copied().collect();
                squares.sort_by(f64::total_cmp);
                squares.get(squares.len().checked_sub(1)? * 9 / 10).copied()
            });
            let (eave, top, source) = match level {
                Some(level) => (level, level, "the ninth decile of the heights of the returns classified as building inside the mapped outline, in 2 m squares: a roof of no simple shape is drawn level"),
                None => (roof.eave, roof.top.max(roof.eave), lidar),
            };
            Some(BuildingPlan {
                way: b.way,
                relation: b.relation,
                kind: b.kind.clone(),
                ground: measured(ground, "ground returns within 3 m of the outline"),
                eave: measured(eave.max(ground + 1.0), source),
                top: measured(top.max(ground + 1.0), source),
                roof: measured(roof.kind, lidar),
                walls: rule(
                    if hangar { material::PAINTED_METAL } else if terminal { material::ARENA_CLADDING } else { material::CONCRETE },
                    "a hangar is of painted metal, a terminal of ribbed panels between its glass, another building of concrete",
                ),
                roofing: rule(
                    if hangar { material::PAINTED_METAL } else if terminal { material::REGIONAL_ROOF + 2 } else { material::ROOFING },
                    "a hangar's roof is of metal, a terminal's a weathered grey membrane, another's a dark one",
                ),
                rectangular: filled > 0.9,
                cab,
            })
        })
        .collect();

    let mut not_made = Vec::new();
    let mut poles = Vec::new();
    for object in &airport.objects {
        match (object.kind.as_str(), object.xy, object.ground, object.top) {
            ("windsock" | "beacon", Some(xy), Some(ground), Some(top)) if top - ground > 1.5 => poles.push(PolePlan {
                kind: object.kind.clone(),
                xy,
                ground: measured(ground, "ground returns within 3 m"),
                top: measured(top, "the highest return within 2 m"),
                radius: rule(if object.kind == "beacon" { 0.3 } else { 0.08 }, "a steel pole of the size such a thing stands on"),
            }),
            // With the masts below.
            ("floodlight", ..) => {}
            (kind, None, ..) => not_made.push(format!("{kind}: {} says there is one; no source says where", object.source)),
            (kind, ..) => not_made.push(format!("{kind} ({}): the lidar has nothing standing there", object.source)),
        }
    }
    let masts = masts(airport);
    poles.extend(masts.iter().map(|mast| {
        let sourced: fn(f64, &str) -> Sourced<f64> = if mast.mapped { measured } else { rule };
        PolePlan {
            kind: "floodlight".into(),
            xy: mast.xy.to_array(),
            ground: sourced(mast.ground, &mast.source),
            top: sourced(mast.top, &mast.source),
            radius: rule(0.2, "a steel mast of the size that carries floodlights"),
        }
    }));
    if !airport.fences.is_empty() {
        not_made.push(format!("{} fences as mapped: chain link is neither a wall nor nothing, and there is no material for it", airport.fences.len()));
    }
    if !airport.parking_positions.is_empty() {
        not_made.push(format!("{} tie-downs as mapped: the map has their places and not which way their marks lie", airport.parking_positions.len()));
    }
    for stand in airport.stands.iter().filter(|s| s.name.as_deref().is_some_and(|name| stand_name(name).is_none())) {
        not_made.push(format!("the name of stand {:?}, way {}: a character has no outline", stand.name.as_deref().unwrap_or_default(), stand.way));
    }
    for b in airport.buildings.iter().filter(|b| b.roof.is_none() || b.ground.is_none()) {
        let reason = if b.unclassified_roof { "no reliable roof fit to non-ground returns" } else { "too few returns classified as building inside its outline" };
        not_made.push(format!("building, {} {}: {reason}", if b.relation { "relation" } else { "way" }, b.way));
    }
    not_made.push("taxiway edge lines, the marks of tie-downs, signs painted on the pavement: no source has them".into());

    let concrete = airport.runways.iter().any(|r| r.surface.starts_with("CONC"));
    Ok(Plan {
        format: FORMAT,
        name: airport.name.clone(),
        attribution: airport.attribution.clone(),
        surface: inventory(if concrete { pavement::kind::CONCRETE } else { pavement::kind::ASPHALT }, "the record's surface for the runways, where the survey has no tone"),
        lights: lights(airport, &runways, &masts),
        runways,
        taxiway_line: rule(0.5 * FOOT, &format!("{AC}, 4.2.5.1")),
        holds,
        stands: (!airport.stands.is_empty()).then(|| StandMarks {
            line: rule(0.15, "ICAO Annex 14, volume I, 5.2.13"),
            stop: rule(1.0, "CAGM 1403, 5.3.1"),
            name: rule([1.0, 1.5], "CAGM 1403, 5.4.1"),
            from: rule(3.0, "a short distance after the line's beginning: ICAO Annex 14, volume I, 5.2.13"),
        }),
        buildings,
        covered: airport.buildings.iter().filter(|b| covered(b)).map(|b| Covered { way: b.way, relation: b.relation }).collect(),
        poles,
        not_made,
    })
}

// ---------------------------------------------------------------------
// The pavement.

/// The quadrilateral of a bar in a runway end's frame.
fn bar_shape(line: &Line, bar: &Bar, kind: u8) -> Mark {
    let at = |s: f64, o: f64| line.at(s, o).to_array();
    let [s0, s1] = bar.stations;
    let [o0, o1] = bar.offsets;
    // Anticlockwise seen from above: the right of the line is clockwise
    // from its direction.
    Mark { kind, corners: [at(s0, o1), at(s1, o1), at(s1, o0), at(s0, o0)] }
}

/// A straight stripe from `a` to `b`, `width` wide.
fn stripe(a: DVec2, b: DVec2, width: f64, kind: u8) -> Mark {
    let left = DVec2::new(-(b - a).y, (b - a).x).normalize_or_zero() * width / 2.0;
    Mark { kind, corners: [(a - left).to_array(), (b - left).to_array(), (b + left).to_array(), (a + left).to_array()] }
}

/// The surface of an area: that of the longest runway whose middle is on it.
fn surface_of(airport: &Airport, area: &crate::airport::Pavement) -> Option<u8> {
    let on = airport.runways.iter().filter(|r| crate::airport::inside(&area.outline, r.line().at(0.5 * r.line().length, 0.0)));
    let runway = on.max_by(|a, b| a.length.total_cmp(&b.length))?;
    Some(if runway.surface.starts_with("CONC") { pavement::kind::CONCRETE } else { pavement::kind::ASPHALT })
}

/// The characters of a stand's name with their places from the first one's
/// left, in the units of `character`, and how wide they are together. None
/// where there is no outline for one of them.
fn stand_name(name: &str) -> Option<(f64, Vec<[[f64; 2]; 4]>)> {
    const APART: f64 = 10.0;
    name.chars().map(|c| character(c.to_ascii_uppercase())).try_fold((-APART, Vec::new()), |(at, mut quads), c| {
        let (width, strokes) = c?;
        quads.extend(strokes.into_iter().map(|quad| quad.map(|[x, y]| [at + APART + x, y])));
        Some((at + APART + width, quads))
    })
}

/// The place a length along a line, and the way on from there.
fn along(line: &[DVec2], mut length: f64) -> Option<(DVec2, DVec2)> {
    for s in line.windows(2) {
        let (side, ahead) = (s[0].distance(s[1]), (s[1] - s[0]).normalize_or_zero());
        if length < side {
            return Some((s[0] + ahead * length, ahead));
        }
        length -= side;
    }
    None
}

/// The paint of a stand: the lead-in line, the stop line and the name. Where
/// two lines begin together, the second name is farther along than the first,
/// which is in the paint `before`.
fn stand_marks(stand: &crate::airport::Stand, marks: &StandMarks, before: &[Mark]) -> Vec<Mark> {
    use pavement::kind::{BLACK, YELLOW};
    let line: Vec<DVec2> = stand.line.iter().map(|&p| DVec2::from_array(p)).collect();
    let width = marks.line.value;
    let mut out: Vec<Mark> = line
        .windows(2)
        .filter(|s| s[0] != s[1])
        .map(|s| {
            let on = (s[1] - s[0]).normalize() * width / 2.0;
            stripe(s[0] - on, s[1] + on, width, YELLOW)
        })
        .collect();
    let way = |a: DVec2, b: DVec2| (b - a).normalize_or_zero();
    let (end, ahead) = (line[line.len() - 1], way(line[line.len() - 2], line[line.len() - 1]));
    let left = ahead.perp();
    out.push(stripe(end + left * width / 2.0, end + left * (marks.stop.value + width / 2.0), width, YELLOW));
    let Some((wide, quads)) = stand.name.as_deref().and_then(stand_name) else { return out };
    let [tall, black] = marks.name.value;
    // Of the characters' 60 units of height, and the margin at each end.
    let (unit, margin) = (tall / 60.0, 0.15);
    let across = wide * unit + 2.0 * margin;
    let middle = |m: &Mark| m.corners.iter().map(|&c| DVec2::from_array(c)).sum::<DVec2>() / 4.0;
    let taken = |p: DVec2| before.iter().any(|m| m.kind == BLACK && middle(m).distance(p) < across.hypot(black));
    let places = (1..).map(|n| along(&line, marks.from.value * f64::from(n)));
    let place = places.map_while(|p| p).find_map(|(p, ahead)| {
        let corner = p + ahead.perp() * (width / 2.0 + 0.3 + across);
        (!taken(corner + (ahead * black - ahead.perp() * across) / 2.0)).then_some((corner, ahead))
    });
    let Some((corner, ahead)) = place else { return out };
    let right = -ahead.perp();
    let at = |x: f64, y: f64| (corner + right * x + ahead * y).to_array();
    out.push(Mark { kind: BLACK, corners: [at(0.0, 0.0), at(across, 0.0), at(across, black), at(0.0, black)] });
    let foot = (black - tall) / 2.0;
    out.extend(quads.into_iter().map(|quad| Mark { kind: YELLOW, corners: quad.map(|[x, y]| at(margin + x * unit, foot + y * unit)) }));
    out
}

/// The airport's pavement as measured, of its runways' surface, and the
/// paint the rules put on it. Each area runs anticlockwise and its
/// holes clockwise.
pub fn pavement(airport: &Airport, plan: &Plan) -> Result<Pavement, String> {
    use pavement::kind::{WHITE, YELLOW};
    let ring = |points: &Vec<[f64; 2]>, anticlockwise: bool| {
        let mut ring = points.clone();
        if ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
        }
        if (pavement::twice_area(&ring) > 0.0) != anticlockwise {
            ring.reverse();
        }
        ring
    };
    let areas = airport
        .pavement
        .iter()
        .map(|area| Area { kind: surface_of(airport, area).unwrap_or(plan.surface.value), outline: ring(&area.outline, true), holes: area.holes.iter().map(|hole| ring(hole, false)).collect() })
        .collect();
    let mut shapes = Vec::new();
    // Taxiway lines first: a runway's markings go over them.
    for taxiway in &airport.taxiways {
        for pair in taxiway.line.windows(2) {
            let (a, b) = (DVec2::from_array(pair[0]), DVec2::from_array(pair[1]));
            // Half a width longer at each end, to meet the next piece
            // round a bend.
            let along = (b - a).normalize_or_zero() * plan.taxiway_line.value / 2.0;
            shapes.push(stripe(a - along, b + along, plan.taxiway_line.value, YELLOW));
        }
    }
    for (stand, marks) in airport.stands.iter().flat_map(|stand| plan.stands.iter().map(move |marks| (stand, marks))) {
        let paint = stand_marks(stand, marks, &shapes);
        shapes.extend(paint);
    }
    for hold in &plan.holds {
        let (p, towards) = (DVec2::from_array(hold.xy), DVec2::from_array(hold.towards_runway));
        let left = DVec2::new(-towards.y, towards.x);
        let w = hold.line.value;
        let [to_left, to_right] = hold.reach.value;
        // From the holding side: solid, space, solid, space, broken,
        // space, broken; the mapped place in the middle of the seven.
        for n in 0..2 {
            let along = (n as f64 * 2.0 - 3.0) * w;
            shapes.push(stripe(p + towards * along + left * to_left, p + towards * along - left * to_right, w, YELLOW));
        }
        let dash = 3.0 * FOOT;
        for n in 2..4 {
            let along = (n as f64 * 2.0 - 3.0) * w;
            // A dash on the centreline, and on to both edges.
            let first = -((to_right - dash / 2.0) / (2.0 * dash)).floor() as i64;
            let last = ((to_left - dash / 2.0) / (2.0 * dash)).floor() as i64;
            for k in first..=last {
                let middle = p + towards * along + left * (k as f64 * 2.0 * dash);
                shapes.push(stripe(middle + left * dash / 2.0, middle - left * dash / 2.0, w, YELLOW));
            }
        }
    }
    for (runway, plan) in airport.runways.iter().zip(&plan.runways) {
        let line = runway.line();
        let half = plan.width.value / 2.0;
        for s in &plan.centreline.value {
            shapes.push(bar_shape(&line, &Bar { stations: *s, offsets: [-plan.centreline_width.value / 2.0, plan.centreline_width.value / 2.0] }, WHITE));
        }
        if let Some(width) = &plan.side_stripes {
            let stations = [plan.ends[0].threshold.value, line.length - plan.ends[1].threshold.value];
            for offsets in [[-half, -half + width.value], [half - width.value, half]] {
                shapes.push(bar_shape(&line, &Bar { stations, offsets }, WHITE));
            }
        }
        for (n, end) in plan.ends.iter().enumerate() {
            let line = if n == 0 { line } else { line.reversed() };
            if let Some(chevrons) = &end.chevrons {
                for &point in &chevrons.value {
                    // Two arms from the point, back and outwards at 45
                    // degrees to the pad's edges; the stripe's width is
                    // across the arm.
                    let w = end.chevron_width * std::f64::consts::SQRT_2;
                    for side in [-1.0, 1.0] {
                        let at = |s: f64, o: f64| line.at(s, side * o);
                        let corners = [at(point, 0.0), at(point - half, half), at(point - half - w, half), at(point - w, 0.0)];
                        // Mirrored, the corners run the other way round.
                        let corners = if side > 0.0 { [corners[3], corners[2], corners[1], corners[0]] } else { corners };
                        shapes.push(Mark { kind: YELLOW, corners: corners.map(|c| c.to_array()) });
                    }
                }
            }
            shapes.extend(end.threshold_bar.iter().map(|bar| bar_shape(&line, &bar.value, WHITE)));
            shapes.extend(end.threshold_stripes.iter().flat_map(|s| &s.value).map(|bar| bar_shape(&line, bar, WHITE)));
            shapes.extend(end.aiming_point.iter().flat_map(|s| &s.value).map(|bar| bar_shape(&line, bar, WHITE)));
            for (c, at) in &end.designator.value {
                let (_, strokes) = character(*c).expect("the plan's characters exist");
                let scale = FOOT * end.designator_scale;
                for quad in strokes {
                    // The character's own right is the pilot's.
                    let corners = quad.map(|[x, y]| line.at(at.stations[0] + y * scale, at.offsets[0] + x * scale));
                    shapes.push(Mark { kind: WHITE, corners: corners.map(|c| c.to_array()) });
                }
            }
        }
    }
    // Anticlockwise, every one: the paver takes the inside of a mark
    // to be on the left of its sides.
    for shape in &shapes {
        if pavement::twice_area(&shape.corners) <= 0.0 {
            return Err(format!("a mark of kind {} runs clockwise", shape.kind));
        }
    }
    let mut footprints = Vec::new();
    let mut footprint = |width: f64, corners: Vec<[f64; 2]>| {
        if width > 0.0 && corners.len() >= 3 {
            footprints.push((width, Area { kind: plan.surface.value, outline: ring(&corners, true), holes: Vec::new() }));
        }
    };
    for runway in &airport.runways {
        let line = runway.line();
        footprint(runway.width, stripe(line.start, line.at(line.length,0.), runway.width, WHITE).corners.to_vec());
    }
    for apron in &airport.aprons {
        // Area divided by the longest span gives a rectangle's width;
        // use the longest side of the axis-aligned box as a span.
        let (lo,hi) = apron.iter().map(|p| DVec2::from_array(*p)).fold(
            (DVec2::splat(f64::INFINITY),DVec2::splat(f64::NEG_INFINITY)),
            |(lo,hi),p| (lo.min(p),hi.max(p)));
        footprint(pavement::twice_area(apron).abs() / (2. * (hi-lo).max_element()), apron.clone());
    }
    for taxiway in &airport.taxiways {
        if let Some(width) = taxiway.width {
            for ends in taxiway.line.windows(2) {
                let (a,b) = (DVec2::from_array(ends[0]),DVec2::from_array(ends[1]));
                if a != b {
                    footprint(width, stripe(a,b,width,WHITE).corners.to_vec());
                }
            }
        }
    }
    Ok(Pavement { plan: airport.plan, height: airport.elevation, areas, footprints, marks: shapes, tone: airport.tone.clone() })
}

// ---------------------------------------------------------------------
// The model.

/// The glass of a terminal's walls, m: estimates from aerial photographs of
/// San Francisco's boarding areas (Wikimedia Commons, "Aerial view of SFO
/// from departing flight, September 2025"). The ramp's storey is closed.
/// The page's finish leaves a sixth of each storey closed above and below
/// its glass (`TERMINAL_WALL`).
const RAMP_STOREY: f64 = 4.5;
/// The storeys of a control tower's cab, m.
const CAB_STOREY: f64 = 4.0;
const TERMINAL_STOREY: f64 = 4.5;
const TERMINAL_BAY: f64 = 3.0;
/// The least height of a wall above its sill that has glass, m.
const LEAST_GLASS: f64 = 1.9;

/// The narrowest ledge between two roofs that a survey tells from none, m:
/// `ON_WALL` of the surveyor's airport.rs.
const LEAST_LEDGE: f64 = 2.5;

/// What a wall is made of: its texture has `units` in a metre up from
/// `foot` and round the walls.
#[derive(Clone, Copy, PartialEq)]
struct Finish {
    material: u8,
    foot: f64,
    units: [f64; 2],
}

impl Finish {
    fn plain(material: u8, foot: f64) -> Finish {
        Finish { material, foot, units: [1.0, 1.0] }
    }
}

/// One of a building's roofs, with its walls from `foot` to `top`.
struct Body {
    grounded: bool,
    foot: f64,
    top: f64,
    rings: Vec<Vec<[f64; 2]>>,
}

/// A wall from its foot to its top, over every roof whose edge is in it.
#[derive(Clone, Copy)]
struct Column {
    grounded: bool,
    foot: f64,
    top: f64,
}

impl Column {
    /// The glass of a terminal's wall, if it is high enough for some: a
    /// pattern on it, which the page filters.
    fn glass(&self, ground: f64) -> Option<Finish> {
        let sill = self.foot + if self.grounded { RAMP_STOREY } else { 0.0 };
        if self.top - sill < LEAST_GLASS {
            return None;
        }
        let storeys = ((self.top - sill) / TERMINAL_STOREY).round().max(1.0);
        // The first storey above the ramp is the halls', whichever
        // body it is of: the texture counts storeys from there.
        let storey = (self.top - sill) / storeys;
        let below = ((sill - ground - RAMP_STOREY) / TERMINAL_STOREY).round().max(0.0);
        Some(Finish { material: material::TERMINAL_WALL, foot: sill - below * storey, units: [1.0 / storey, 1.0 / TERMINAL_BAY] })
    }
}

/// The wall that each side of the bodies is a part of, by the numbers of
/// its body, ring and side. A survey cuts one wall at each height of the
/// roofs behind it. Gives each ring the corners that others have on its
/// sides, so that a side is in one wall along its length.
fn columns(bodies: &mut [Body]) -> HashMap<(usize, usize, usize), Column> {
    const ON: f64 = 1e-6;
    let corners: Vec<DVec2> = bodies.iter().flat_map(|b| &b.rings).flatten().map(|p| DVec2::from_array(*p)).collect();
    for ring in bodies.iter_mut().flat_map(|b| &mut b.rings) {
        *ring = (0..ring.len()).flat_map(|n| {
            let (a, b) = (DVec2::from_array(ring[n]), DVec2::from_array(ring[(n + 1) % ring.len()]));
            let along = (b - a) / (b - a).length().max(f64::MIN_POSITIVE);
            let mut on: Vec<(f64, DVec2)> = corners.iter().map(|&c| ((c - a).dot(along), c)).filter(|(t, c)| *t > ON && *t < a.distance(b) - ON && (a + along * *t).distance(*c) < ON).collect();
            on.sort_by(|p, q| p.0.total_cmp(&q.0));
            on.dedup_by(|p, q| p.0 - q.0 < ON);
            std::iter::once(a).chain(on.into_iter().map(|(_, c)| c)).map(|p| p.to_array())
        }).collect();
    }
    // A side by its ends, to a micrometre.
    let end = |p: [f64; 2]| p.map(|x| (x / ON).round() as i64);
    let mut stacks: HashMap<[[i64; 2]; 2], Vec<(usize, usize, usize)>> = HashMap::new();
    for (n, body) in bodies.iter().enumerate() {
        for (k, ring) in body.rings.iter().enumerate() {
            for side in 0..ring.len() {
                stacks.entry([end(ring[side]), end(ring[(side + 1) % ring.len()])]).or_default().push((n, k, side));
            }
        }
    }
    let mut out = HashMap::new();
    for mut stack in stacks.into_values() {
        stack.sort_by(|a, b| bodies[a.0].foot.total_cmp(&bodies[b.0].foot));
        let mut walls: Vec<(Column, Vec<(usize, usize, usize)>)> = Vec::new();
        for at in stack {
            let Body { grounded, foot, top, .. } = bodies[at.0];
            match walls.last_mut() {
                // The foot of a roof is in the one below it.
                Some((column, sides)) if foot <= column.top + ON => {
                    column.top = column.top.max(top);
                    sides.push(at);
                }
                _ => walls.push((Column { grounded, foot, top }, vec![at])),
            }
        }
        out.extend(walls.into_iter().flat_map(|(column, sides)| sides.into_iter().map(move |at| (at, column))));
    }
    out
}

/// A roof's outline with its walls on those of the lower roofs wherever it
/// is within `reach` of them, by the same corners: no ledge is narrower.
fn standing(ring: &[DVec2], below: &[&[DVec2]], reach: f64) -> Vec<DVec2> {
    // The nearest wall below a corner: its ring, how far round it, in
    // corners, and the place. A corner of it goes before its sides.
    let on = |p: DVec2| {
        let nearest = |places: &mut dyn Iterator<Item = (usize, f64, DVec2)>| places.min_by(|a, b| a.2.distance(p).total_cmp(&b.2.distance(p))).filter(|q| q.2.distance(p) < reach);
        let corners = &mut below.iter().enumerate().flat_map(|(k, ring)| ring.iter().enumerate().map(move |(n, &q)| (k, n as f64, q)));
        let sides = &mut below.iter().enumerate().flat_map(|(k, ring)| {
            (0..ring.len()).map(move |n| {
                let (a, b) = (ring[n], ring[(n + 1) % ring.len()]);
                let t = ((p - a).dot(b - a) / (b - a).length_squared().max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
                (k, n as f64 + t, a.lerp(b, t))
            })
        });
        nearest(corners).or_else(|| nearest(sides))
    };
    // A side that passes a corner below has one there.
    let split = (0..ring.len()).flat_map(|n| {
        let (a, b) = (ring[n], ring[(n + 1) % ring.len()]);
        let beside = |&c: &DVec2| {
            let t = (c - a).dot(b - a) / (b - a).length_squared().max(f64::MIN_POSITIVE);
            (t > 0.0 && t < 1.0 && a.lerp(b, t).distance(c) < reach).then_some(t)
        };
        let mut at: Vec<f64> = below.iter().flat_map(|ring| ring.iter()).filter_map(beside).collect();
        at.sort_by(f64::total_cmp);
        std::iter::once(a).chain(at.into_iter().map(move |t| a.lerp(b, t)))
    });
    let placed: Vec<_> = split.map(|p| (p, on(p))).collect();
    let mut out: Vec<DVec2> = Vec::new();
    for (n, &(p, at)) in placed.iter().enumerate() {
        let (q, to) = placed[(n + 1) % placed.len()];
        let (from, until) = (at.map_or(p, |a| a.2), to.map_or(q, |b| b.2));
        out.push(from);
        // Between two places on one ring, that ring's corners.
        if let (Some((k, s, _)), Some((l, e, _))) = (at, to)
            && k == l
        {
            // The one way round it, or the other.
            let count = below[k].len();
            let way = |s: f64, e: f64| -> Vec<DVec2> {
                let e = if e < s { e + count as f64 } else { e };
                (s.floor() as usize + 1..e.ceil() as usize).map(|c| below[k][c % count]).collect()
            };
            let back = way(e, s).into_iter().rev().collect();
            let near = |c: &DVec2| {
                let t = ((*c - from).dot(until - from) / (until - from).length_squared().max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
                from.lerp(until, t).distance(*c) < reach
            };
            out.extend([way(s, e), back].into_iter().find(|between| between.iter().all(near)).into_iter().flatten());
        }
    }
    out.dedup();
    while out.len() > 1 && out.first() == out.last() {
        out.pop();
    }
    out
}

/// A roof's triangles, as pieces of three or four corners anticlockwise:
/// two that share a side are one where the four corners are convex. The
/// fourth corner of a piece of three is its third.
fn quads(corners: &[DVec2], triangles: &[usize]) -> Vec<[usize; 4]> {
    let turn = |a: usize, b: usize, c: usize| (corners[b] - corners[a]).perp_dot(corners[c] - corners[a]);
    let pieces: Vec<[usize; 3]> = triangles
        .chunks_exact(3)
        .map(|t| if turn(t[0], t[1], t[2]) < 0.0 { [t[0], t[2], t[1]] } else { [t[0], t[1], t[2]] })
        .filter(|t| turn(t[0], t[1], t[2]) > 0.0)
        .collect();
    let sides: HashMap<(usize, usize), (usize, usize)> = pieces.iter().enumerate().flat_map(|(n, t)| (0..3).map(move |k| ((t[k], t[(k + 1) % 3]), (n, t[(k + 2) % 3])))).collect();
    let mut taken = vec![false; pieces.len()];
    let mut out = Vec::new();
    for (n, t) in pieces.iter().enumerate() {
        if std::mem::replace(&mut taken[n], true) {
            continue;
        }
        let joined = (0..3).find_map(|k| {
            let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            // The other triangle on the side from a to b, and its far corner.
            let &(other, d) = sides.get(&(b, a))?;
            (!taken[other] && turn(c, a, d) > 0.0 && turn(d, b, c) > 0.0).then_some((other, [c, a, d, b]))
        });
        out.push(match joined {
            Some((other, quad)) => { taken[other] = true; quad }
            None => [t[0], t[1], t[2], t[2]],
        });
    }
    out
}

fn middle(ring: &[[f64; 2]]) -> DVec2 {
    ring.iter().fold(DVec2::ZERO, |sum, p| sum + DVec2::from_array(*p)) / ring.len() as f64
}

/// A cross-section in metres: corners clockwise in (right, up), which
/// is anticlockwise for someone the sweep comes towards, each side with
/// its material; and whether the last corner joins the first.
struct Profile {
    corners: Vec<[f64; 2]>,
    materials: Vec<u8>,
    closed: bool,
    /// The texture's units in a metre across.
    across: f64,
}

struct Maker<'a> {
    airport: &'a Airport,
    origin: DVec3,
    templates: Vec<Template>,
    known: HashMap<Vec<u64>, u16>,
    sweeps: Vec<Sweep>,
}

impl Maker<'_> {
    fn template(&mut self, template: Template) -> u16 {
        let key: Vec<u64> = template
            .vertices
            .iter()
            .flat_map(|v| [v.u.to_bits() as u64, v.v.to_bits() as u64, v.across.to_bits() as u64, v.material as u64, (v.normal[0].to_bits() as u64) << 32 | v.normal[1].to_bits() as u64, v.normal[2].to_bits() as u64])
            .collect();
        if let Some(&n) = self.known.get(&key) {
            return n;
        }
        self.templates.push(template);
        self.known.insert(key, self.templates.len() as u16 - 1);
        self.templates.len() as u16 - 1
    }

    fn local(&self, xy: DVec2, height: f64) -> Vec3 {
        (self.airport.position(xy.to_array(), height) - self.origin).as_vec3()
    }

    /// Carries a profile from `from` to `to`, plan coordinates, with
    /// the profile's up being up and its right `right`, a unit vector
    /// of the plan (or of space, with `right_up`); `base` is the height
    /// of the profile's zero. Ends are closed with fans where `caps`.
    #[allow(clippy::too_many_arguments)]
    fn sweep(&mut self, profile: &Profile, places: &[(Vec3, f32)], right: Vec3, up: Vec3, caps: bool) {
        let (lo, hi) = profile.corners.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(lo, hi), c| ([lo[0].min(c[0]), lo[1].min(c[1])], [hi[0].max(c[0]), hi[1].max(c[1])]));
        let middle = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        let half = [((hi[0] - lo[0]) / 2.0).max(1e-3), ((hi[1] - lo[1]) / 2.0).max(1e-3)];
        let uv = |c: [f64; 2]| (((c[0] - middle[0]) / half[0]) as f32, ((c[1] - middle[1]) / half[1]) as f32);
        let count = profile.corners.len();
        let sides = if profile.closed { count } else { count - 1 };
        let mut side = Template::default();
        let mut cap = Template::default();
        let mut around = 0.0;
        for n in 0..sides {
            let (a, b) = (profile.corners[n], profile.corners[(n + 1) % count]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let length = dx.hypot(dy);
            if length == 0.0 {
                continue;
            }
            // Clockwise in (right, up): the outside is on the left.
            let normal = [(-dy / length) as f32, (dx / length) as f32, 0.0];
            let first = side.vertices.len() as u16;
            for (corner, across) in [(a, around * profile.across), (b, (around + length) * profile.across)] {
                let (u, v) = uv(corner);
                side.vertices.push(TemplateVertex { u, v, normal, material: profile.materials[n], light: 1.0, across: across as f32 });
            }
            side.edges.push([first, first + 1]);
            around += length;
        }
        for (n, &corner) in profile.corners.iter().enumerate() {
            let (u, v) = uv(corner);
            cap.vertices.push(TemplateVertex { u, v, normal: [0.0, 0.0, 1.0], material: profile.materials[n.min(profile.materials.len() - 1)], light: 1.0, across: 0.0 });
            cap.edges.push([n as u16, ((n + 1) % count) as u16]);
        }
        let ring = |&(at, along): &(Vec3, f32), half: [f32; 2]| Ring {
            anchor: at + right * middle[0] as f32 + up * middle[1] as f32,
            right,
            up,
            half,
            along,
            light: 1.0,
            shape: Vec::new(),
            sky: Vec::new(),
        };
        let h = [half[0] as f32, half[1] as f32];
        let reach = places[0].0.distance(places[places.len() - 1].0) / 2.0;
        let t = self.template(side);
        self.sweeps.push(Sweep { template: t, reach, rings: places.iter().map(|p| ring(p, h)).collect() });
        if caps {
            // The far end faces along the sweep; the near end the other
            // way, which a cap template with its normal turned gives.
            let (first, last) = (places[0], places[places.len() - 1]);
            let mut back = cap.clone();
            for v in &mut back.vertices {
                v.normal = [0.0, 0.0, -1.0];
            }
            let (t_far, t_near) = (self.template(cap), self.template(back));
            self.sweeps.push(Sweep { template: t_far, reach, rings: vec![ring(&last, h), ring(&last, [0.0, 0.0])] });
            self.sweeps.push(Sweep { template: t_near, reach, rings: vec![ring(&first, [0.0, 0.0]), ring(&first, h)] });
        }
    }

    /// A box on the ground: `half` along `axis` and across it, from
    /// `bottom` to `top`, with a lid.
    fn block(&mut self, centre: DVec2, axis: DVec2, half: [f64; 2], bottom: f64, top: f64, walls: u8, lid: u8) {
        let profile = Profile {
            corners: vec![[-half[1], bottom], [-half[1], top], [half[1], top], [half[1], bottom]],
            materials: vec![walls, lid, walls],
            closed: false,
            across: 1.0,
        };
        self.along(&profile, centre, axis, half[0]);
    }

    /// Carries a profile whose heights are above the ellipsoid along
    /// `axis` through `centre`, `half` either way.
    fn along(&mut self, profile: &Profile, centre: DVec2, axis: DVec2, half: f64) {
        let plan = &self.airport.plan;
        let right = DVec2::new(axis.y, -axis.x);
        let space = |v: DVec2| (plan.east() * v.x + plan.north() * v.y).as_vec3();
        // The profile's heights are taken from the ellipsoid's surface
        // under each end.
        let places = [-half, half].map(|s| (self.local(centre + axis * s, 0.0), (s + half) as f32));
        self.sweep(profile, &places, space(right), plan.up().as_vec3(), true);
    }

    /// A body on an outline, anticlockwise in the plan, and its holes,
    /// clockwise: upright walls from `bottom` to `top` and a level roof. A
    /// ring's side has the `finish` of its numbers. The
    /// roof's corners are the walls' to the bit: no pixel falls between them.
    /// So are those of two bodies with one box `(low, high)`.
    fn body(&mut self, rings: &[Vec<[f64; 2]>], (low, high): (DVec2, DVec2), [bottom, top]: [f64; 2], finish: impl Fn(usize, usize) -> Finish, lid: u8) -> Result<(), String> {
        let corners: Vec<DVec2> = rings.iter().flatten().map(|p| DVec2::from_array(*p)).collect();
        let (centre, half) = ((low + high) / 2.0, ((high - low) / 2.0).max(DVec2::splat(1e-3)));
        // Seen from above, with north as the ring's right and east as its up.
        let uv = |p: DVec2| [((p.y - centre.y) / half.y) as f32, ((p.x - centre.x) / half.x) as f32];
        let (north, east) = (self.airport.plan.north().as_vec3(), self.airport.plan.east().as_vec3());
        let ring = |anchor, along: f64, shape| Ring { anchor, right: north, up: east, half: [half.y as f32, half.x as f32], along: along as f32, light: 1.0, shape, sky: Vec::new() };
        let (under, over) = (self.local(centre, bottom), self.local(centre, top));
        let reach = ((top - bottom) / 2.0) as f32;

        // The sides of one finish are one sweep.
        let mut finished: Vec<(Finish, Template)> = Vec::new();
        for (k, ring) in rings.iter().enumerate() {
            let mut around = 0.0;
            for (n, a) in ring.iter().enumerate() {
                let (a, b) = (DVec2::from_array(*a), DVec2::from_array(ring[(n + 1) % ring.len()]));
                let length = a.distance(b);
                if length == 0.0 {
                    continue;
                }
                let out = (b - a) / length;
                let finish = finish(k, n);
                let at = finished.iter().position(|(f, _)| *f == finish).unwrap_or_else(|| {
                    finished.push((finish, Template::default()));
                    finished.len() - 1
                });
                let sides = &mut finished[at].1;
                let first = sides.vertices.len() as u16;
                for (at, across) in [(a, around), (b, around + length)] {
                    let [u, v] = uv(at);
                    sides.vertices.push(TemplateVertex { u, v, normal: [-out.x as f32, out.y as f32, 0.0], material: finish.material, light: 1.0, across: (across * finish.units[1]) as f32 });
                }
                sides.edges.push([first, first + 1]);
                around += length;
            }
        }
        for (Finish { foot, units, .. }, sides) in finished {
            let template = self.template(sides);
            self.sweeps.push(Sweep { template, reach, rings: vec![ring(under, (bottom - foot) * units[0], Vec::new()), ring(over, (top - foot) * units[0], Vec::new())] });
        }

        let holes: Vec<usize> = rings.iter().scan(0, |at, ring| { *at += ring.len(); Some(*at) }).take(rings.len() - 1).collect();
        let flat: Vec<f64> = corners.iter().flat_map(|p| p.to_array()).collect();
        let triangles = earcutr::earcut(&flat, &holes, 2).map_err(|e| format!("triangulating a roof: {e:?}"))?;
        // Each piece is a strip from its first side to the opposite one.
        let mut roof = Template::default();
        let (mut near, mut far) = (Vec::new(), Vec::new());
        for [a, b, c, d] in quads(&corners, &triangles) {
            let first = roof.vertices.len() as u16;
            for (from, to) in [(a, d), (b, c)] {
                let [u, v] = uv(corners[from]);
                roof.vertices.push(TemplateVertex { u, v, normal: [0.0, 0.0, 1.0], material: lid, light: 1.0, across: 0.0 });
                near.push([u, v]);
                far.push(uv(corners[to]));
            }
            roof.edges.push([first, first + 1]);
        }
        if !near.is_empty() {
            let template = self.template(roof);
            self.sweeps.push(Sweep { template, reach, rings: vec![ring(over, top - bottom, near), ring(over, top - bottom, far)] });
        }
        Ok(())
    }

    fn building(&mut self, building: &Building, plan: &BuildingPlan, tolerance: f64) -> Result<(), String> {
        let bottom = plan.ground.value - EMBED;
        let (eave, mut top) = (plan.eave.value, plan.top.value);
        // A shaft ends in its cab.
        if let Some(cab) = &plan.cab
            && 2.0 * cab.radius.value >= left_out(tolerance)
        {
            let shaft = building.half[0] / cab.radius.value;
            self.cab(cab, shaft as f32, plan.walls.value);
            top = cab.bottom.value;
        }
        let eave = eave.min(top);
        let (walls, roofing) = (plan.walls.value, plan.roofing.value);
        let (centre, axis) = (DVec2::from_array(building.centre), DVec2::from_array(building.axis));
        let [long, wide] = building.half;
        // A roof that rises less than the tolerance is level, half way up.
        let kind = if top - eave <= tolerance { RoofKind::Flat } else { plan.roof.value };
        let level = (eave + top) / 2.0;
        if !building.terraces.is_empty() && tolerance < 2.0 * wide {
            return self.terraces(building, plan, tolerance);
        }
        if !plan.rectangular && tolerance < 2.0 * long {
            // An outline that is no rectangle gets a level roof: its
            // eave where the lidar's heights follow, half way up
            // otherwise. Its outline straightened to half the tolerance,
            // as a girder bridge's deck is: a terminal's hundreds of
            // corners are a few dozen from afar.
            let points: Vec<DVec2> = building.outline.iter().map(|p| DVec2::from_array(*p)).collect();
            let kept: Vec<[f64; 2]> = crate::airport::simplified(&points, tolerance / 2.0).iter().map(|p| p.to_array()).collect();
            let outline = if kept.len() >= 3 && crate::pavement::twice_area(&kept).signum() == crate::pavement::twice_area(&building.outline).signum() { kept } else { building.outline.clone() };
            let within = outline.iter().map(|p| DVec2::from_array(*p)).fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(low, high), p| (low.min(p), high.max(p)));
            self.body(&[outline], within, [bottom, level], |_, _| Finish::plain(walls, bottom), roofing)?;
        } else {
            let profile = |corners: Vec<[f64; 2]>| {
                let sides = corners.len() - 1;
                Profile { materials: (0..sides).map(|n| if n == 0 || n == sides - 1 { walls } else { roofing }).collect(), corners, closed: false, across: 1.0 }
            };
            match (kind, building.roof.as_ref().and_then(|r| r.rise)) {
                (RoofKind::Gable, _) => self.along(&profile(vec![[-wide, bottom], [-wide, eave], [0.0, top], [wide, eave], [wide, bottom]]), centre, axis, long),
                (RoofKind::Arched, _) => {
                    // A parabola in as many pieces as keep within the tolerance.
                    let pieces = (2.0 * ((top - eave) / (8.0 * tolerance)).sqrt().ceil()).clamp(2.0, 16.0) as usize;
                    let mut corners = vec![[-wide, bottom]];
                    corners.extend((0..=pieces).map(|n| {
                        let v = -1.0 + 2.0 * n as f64 / pieces as f64;
                        [v * wide, top - (top - eave) * v * v]
                    }));
                    corners.push([wide, bottom]);
                    self.along(&profile(corners), centre, axis, long)
                }
                // `rise` is in the building's axes: along its axis,
                // and across it to the left.
                (RoofKind::Shed, Some(rise)) if rise[0].abs() < 0.7 => {
                    // The profile's right is the right of the axis.
                    let (l, r) = if rise[1] > 0.0 { (top, eave) } else { (eave, top) };
                    self.along(&profile(vec![[-wide, bottom], [-wide, l], [wide, r], [wide, bottom]]), centre, axis, long)
                }
                (RoofKind::Shed, Some(rise)) => {
                    // It rises along the building: carried across it,
                    // to the left, which has the axis on its right.
                    let (l, r) = if rise[0] > 0.0 { (eave, top) } else { (top, eave) };
                    self.along(&profile(vec![[-long, bottom], [-long, l], [long, r], [long, bottom]]), centre, DVec2::new(-axis.y, axis.x), wide)
                }
                _ => self.block(centre, axis, [long, wide], bottom, level, walls, roofing),
            }
        }
        Ok(())
    }

    /// The outlines of a building's roofs, each straightened to the
    /// tolerance and then set on the lower ones.
    fn outlines(building: &Building, tolerance: f64) -> Vec<Vec<Vec<[f64; 2]>>> {
        let mut outlines: Vec<Vec<Vec<[f64; 2]>>> = Vec::new();
        for terrace in &building.terraces {
            let below: Vec<Vec<DVec2>> = outlines.iter().flatten().map(|ring| ring.iter().map(|p| DVec2::from_array(*p)).collect()).collect();
            let below: Vec<&[DVec2]> = below.iter().map(|ring| &ring[..]).collect();
            let whole = |kept: &[[f64; 2]], ring: &[[f64; 2]]| kept.len() >= 3 && crate::pavement::twice_area(kept).signum() == crate::pavement::twice_area(ring).signum();
            let rings = terrace.rings.iter().enumerate().filter_map(|(k, ring)| {
                let points: Vec<DVec2> = ring.iter().map(|p| DVec2::from_array(*p)).collect();
                let kept = crate::airport::simplified(&points, tolerance);
                let array = |ring: &[DVec2]| -> Vec<[f64; 2]> { ring.iter().map(|p| p.to_array()).collect() };
                [array(&standing(&kept, &below, LEAST_LEDGE.max(tolerance))), array(&kept)].into_iter().find(|kept| whole(kept, ring)).or_else(|| (k == 0).then(|| ring.clone()))
            }).collect();
            outlines.push(rings);
        }
        outlines
    }

    /// A building of several roofs, each standing on the one below it. A
    /// terminal's walls have bands of glass above the ramp.
    fn terraces(&mut self, building: &Building, plan: &BuildingPlan, tolerance: f64) -> Result<(), String> {
        let (walls, roofing) = (plan.walls.value, plan.roofing.value);
        // What a coarser level leaves out is less than its tolerance high.
        // What stands on that has its foot where that had it.
        let mut feet: Vec<Option<f64>> = Vec::new();
        let mut out: Vec<[f64; 2]> = Vec::new();
        for (n, terrace) in building.terraces.iter().enumerate() {
            let foot = out.iter().rev().fold(terrace.bottom, |foot, &[from, to]| if foot > from && foot <= to { from } else { foot });
            let kept = n == 0 || terrace.top - foot >= tolerance;
            if !kept {
                out.push([foot, terrace.top]);
            }
            feet.push(kept.then_some(foot));
        }
        // The highest first: from above, its roof hides the ones below it
        // before the page shades them.
        let outlines = Self::outlines(building, tolerance);
        let within = outlines.iter().flatten().flatten().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(low, high), p| (low.min(DVec2::from_array(*p)), high.max(DVec2::from_array(*p))));
        let ground = plan.ground.value;
        let mut bodies: Vec<Body> = building.terraces.iter().zip(outlines).zip(feet).filter_map(|((terrace, rings), foot)| {
            let foot = foot?;
            Some(Body { grounded: foot <= ground, foot, top: terrace.top, rings })
        }).collect();
        let columns = if plan.kind == "terminal" { columns(&mut bodies) } else { HashMap::new() };
        for (n, body) in bodies.iter().enumerate().rev() {
            let bottom = if body.grounded { body.foot - EMBED } else { body.foot };
            let finish = |ring: usize, side: usize| {
                columns.get(&(n, ring, side)).and_then(|column| column.glass(ground)).unwrap_or(Finish::plain(walls, bottom))
            };
            self.body(&body.rings, within, [bottom, body.top], finish, roofing)?;
        }
        Ok(())
    }

    /// A control tower's cab, of eight sides, on a shaft `shaft` of its width.
    fn cab(&mut self, cab: &CabPlan, shaft: f32, walls: u8) {
        const SIDES: usize = 8;
        let corners = (0..SIDES)
            .map(|n| {
                // Clockwise in (right, up).
                let angle = -std::f64::consts::TAU * n as f64 / SIDES as f64;
                [cab.radius.value * angle.cos(), cab.radius.value * angle.sin()]
            })
            .collect();
        let mut profile = Profile { corners, materials: vec![walls; SIDES], closed: true, across: 1.0 };
        let xy = DVec2::from_array(cab.xy);
        let (north, east) = (self.airport.plan.north().as_vec3(), self.airport.plan.east().as_vec3());
        let foot = cab.bottom.value;
        let at = |maker: &Self, height: f64| (maker.local(xy, height), (height - foot) as f32);
        let glass = cab.top.value - CAB_STOREY;
        let closed = [at(self, foot), at(self, foot + CAB_STOREY), at(self, glass)];
        self.sweep(&profile, &closed, north, east, false);
        if let Some(ring) = self.sweeps.last_mut().and_then(|sweep| sweep.rings.first_mut()) {
            ring.half = ring.half.map(|half| half * shaft);
        }
        profile.materials = vec![material::UNLIT_GLAZING; SIDES];
        let eave = cab.top.value - 0.5;
        let glazed = [at(self, glass), at(self, eave)];
        self.sweep(&profile, &glazed, north, east, false);
        profile.materials = vec![walls; SIDES];
        let roof = [at(self, eave), at(self, cab.top.value)];
        self.sweep(&profile, &roof, north, east, true);
    }

    /// A round pole from the ground to `top`, of as many sides as the
    /// tolerance asks.
    fn pole(&mut self, xy: DVec2, bottom: f64, top: f64, radius: f64, tolerance: f64, material: u8) {
        let sides = if radius > 4.0 * tolerance { 8 } else { 4 };
        let corners: Vec<[f64; 2]> = (0..sides)
            .map(|n| {
                // Clockwise in (right, up).
                let angle = -std::f64::consts::TAU * n as f64 / sides as f64;
                [radius * angle.cos(), radius * angle.sin()]
            })
            .collect();
        let plan = &self.airport.plan;
        let places = [(self.local(xy, bottom), 0.0), (self.local(xy, top), (top - bottom) as f32)];
        self.sweep(&Profile { corners, materials: vec![material; sides], closed: true, across: 1.0 }, &places, plan.north().as_vec3(), plan.east().as_vec3(), true);
    }
}

/// What stands on the airport, at a tolerance.
pub fn model(airport: &Airport, plan: &Plan, tolerance: f64) -> Result<Model, String> {
    let origin = airport.position([0.0, 0.0], airport.elevation);
    let mut maker = Maker { airport, origin, templates: Vec::new(), known: HashMap::new(), sweeps: Vec::new() };
    for building_plan in &plan.buildings {
        let building = airport.buildings.iter().find(|b| (b.way, b.relation) == (building_plan.way, building_plan.relation)).ok_or("a planned building is not in the description")?;
        let height = building_plan.top.value - building_plan.ground.value;
        if (2.0 * building.half[0]).max(height) < left_out(tolerance) {
            continue;
        }
        maker.building(building, building_plan, tolerance)?;
    }
    for pole in &plan.poles {
        let xy = DVec2::from_array(pole.xy);
        let (ground, top, radius) = (pole.ground.value, pole.top.value, pole.radius.value);
        if 2.0 * radius <= left_out(tolerance) {
            continue;
        }
        if pole.kind == "windsock" {
            // The cone is 8 ft of fabric on an 18 in ring (FAA AC
            // 150/5345-27, size 1), drawn hanging level to the east
            // until there is wind to draw it in: a block.
            let cone = 8.0 * FOOT;
            maker.pole(xy, ground - EMBED, top - 0.25, radius, tolerance, material::GALVANIZED_STEEL);
            maker.block(xy + DVec2::X * (cone / 2.0 + radius), DVec2::X, [cone / 2.0, 0.2], top - 0.5, top, material::WINDSOCK, material::WINDSOCK);
        } else if pole.kind == "floodlight" {
            // The heads in one block across the top of the mast.
            maker.pole(xy, ground - EMBED, top, radius, tolerance, material::GALVANIZED_STEEL);
            maker.block(xy, DVec2::X, [1.6, 0.45], top, top + 0.5, material::PAINTED_STEEL, material::PAINTED_STEEL);
        } else {
            // The beacon: a drum 0.9 m across on its pole.
            maker.pole(xy, ground - EMBED, top - 0.9, radius, tolerance, material::GALVANIZED_STEEL);
            maker.pole(xy, top - 0.9, top, 0.45, tolerance, material::PAINTED_STEEL);
        }
    }
    Ok(Model { origin, tolerance: tolerance as f32, lines: Vec::new(), templates: maker.templates, sweeps: maker.sweeps }.rounded())
}

/// The airport's lights as the page draws them, from the plan: each on
/// the ellipsoid under its place, standing `mount` above the ground the
/// page draws there, or at the height the lidar measured.
pub fn light_set(airport: &Airport, plan: &Plan) -> lights::Set {
    let frame = &airport.plan;
    let lights = plan
        .lights
        .iter()
        .map(|l| {
            let xy = DVec2::from_array(l.xy);
            let (at, ground) = match l.height {
                Some(height) => (frame.on_ellipsoid(xy, height), false),
                None => (frame.on_ellipsoid(xy, 0.0), true),
            };
            // The plan's azimuth as a true one at the light.
            let (s, c) = l.facing.to_radians().sin_cos();
            let way = frame.east() * s + frame.north() * c;
            let [north, _, _] = lights::ground_axes(at, 0.0);
            let [east, _, _] = lights::ground_axes(at, 90.0);
            let facing = way.dot(east).atan2(way.dot(north)).to_degrees();
            // REILs flash together, a runway end's pair with one phase;
            // a beacon turns from where it is.
            let phase_at = match (l.kind.as_str(), &l.runway) {
                ("runway_end_identifier", Some(end)) => airport.runways.iter().flat_map(|r| &r.ends).find(|e| &e.id == end).map_or(at, |e| DVec3::from_array(e.position)),
                _ => at,
            };
            lights::Light {
                what: l.kind.clone(),
                at: at.to_array(),
                ground,
                mount: l.mount as f32,
                facing: facing as f32,
                fixture: l.fixture,
                phase: lights::phase(phase_at),
            }
        })
        .collect();
    let mut sources: Vec<String> = plan.lights.iter().map(|l| format!("{}: {}", l.kind, l.source)).collect();
    sources.sort();
    sources.dedup();
    lights::Set { format: lights::FORMAT, name: airport.name.clone(), attribution: airport.attribution.clone(), sources, lights }
}

/// A box that holds the model at every level and the pavement: its
/// middle and three half-axes, east, north and up.
pub fn bounds(airport: &Airport, pavement: &Pavement, finest: &mesh::Mesh) -> (DVec3, [DVec3; 3]) {
    let plan = &airport.plan;
    let mut low = DVec3::splat(f64::INFINITY);
    let mut high = DVec3::splat(f64::NEG_INFINITY);
    for vertex in &finest.vertices {
        let p = plan.of(finest.origin + vertex.position.as_dvec3());
        (low, high) = (low.min(p), high.max(p));
    }
    let [west, south, east, north] = pavement.bounds();
    let ground = plan.of(airport.position([0.0, 0.0], airport.elevation)).z;
    (low, high) = (low.min(DVec3::new(west, south, ground - 2.0)), high.max(DVec3::new(east, north, ground + 2.0)));
    let middle = (low + high) / 2.0;
    let half = (high - low) / 2.0 + 0.5;
    (plan.position(middle), [plan.east() * half.x, plan.north() * half.y, plan.up() * half.z])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_stripes_are_the_tables() {
        // Table 2-2, by half: 60 ft has four in all, 75 six, 100 eight,
        // 150 twelve, 200 sixteen; and the note's 125 ft has ten.
        for (width, count) in [(60.0, 2), (75.0, 3), (100.0, 4), (150.0, 6), (200.0, 8), (125.0, 5), (70.0, 2), (300.0, 8)] {
            assert_eq!(threshold_stripes(width * FOOT).len(), count, "{width} ft");
        }
        let stripes = threshold_stripes(150.0 * FOOT);
        // The middle pair 11.5 ft apart, the pattern 69 ft either side.
        assert!((stripes[0][0] - 5.75 * FOOT).abs() < 1e-9 && (stripes[5][1] - 69.0 * FOOT).abs() < 1e-9);
    }

    #[test]
    fn the_centreline_fills_its_length() {
        let (stripe, gap) = (120.0 * FOOT, 80.0 * FOOT);
        // An exact fit is the pattern itself.
        let exact = centreline(100.0, 100.0 + 5.0 * stripe + 4.0 * gap);
        assert_eq!(exact.len(), 5);
        assert!(exact.iter().all(|s| (s[1] - s[0] - stripe).abs() < 1e-9));
        for length in [2011.0, 1000.0, 2500.0, 12_000.0, 441.0, 290.0] {
            let stripes = centreline(50.0, 50.0 + length * FOOT);
            let (first, last) = (stripes[0], stripes[stripes.len() - 1]);
            assert!((first[0] - 50.0).abs() < 1e-9 && (last[1] - 50.0 - length * FOOT).abs() < 1e-6, "{length}: {stripes:?}");
            // Symmetric, none shorter than 80 ft or longer than 120, no
            // gap under 40 ft.
            for (n, s) in stripes.iter().enumerate() {
                let mirror = stripes[stripes.len() - 1 - n];
                assert!(((s[1] - s[0]) - (mirror[1] - mirror[0])).abs() < 1e-6);
                assert!(s[1] - s[0] >= 80.0 * FOOT - 1e-6 && s[1] - s[0] <= stripe + 1e-9, "{length}: {}", (s[1] - s[0]) / FOOT);
            }
            for pair in stripes.windows(2) {
                let between = pair[1][0] - pair[0][1];
                assert!(between >= 40.0 * FOOT && between <= gap + 1e-9, "{length}: a gap of {} ft", between / FOOT);
            }
        }
    }

    #[test]
    fn a_centreline_too_short_to_adjust_is_centred() {
        let one = centreline(0.0, 130.0 * FOOT);
        assert_eq!(one.len(), 1);
        assert!((one[0][0] - 5.0 * FOOT).abs() < 1e-9 && (one[0][1] - 125.0 * FOOT).abs() < 1e-9);
        assert!(centreline(0.0, 100.0 * FOOT).is_empty());
    }

    #[test]
    fn designators_are_centred_and_fit() {
        // Painting note 2's example: 14 is 7 + 15 + 25 = 47 ft across.
        let (boxes, scale) = designator("14", 150.0 * FOOT, 10.0).unwrap();
        assert_eq!(scale, 1.0);
        assert!((boxes[0].1.offsets[0] + 23.5 * FOOT).abs() < 1e-9 && (boxes[1].1.offsets[1] - 23.5 * FOOT).abs() < 1e-9);
        assert!((boxes[1].1.offsets[0] - boxes[0].1.offsets[1] - 15.0 * FOOT).abs() < 1e-9);
        // 7R: the letter below, the number 20 ft beyond it.
        let (boxes, _) = designator("07R", 150.0 * FOOT, 10.0).unwrap();
        assert_eq!(boxes.iter().map(|b| b.0).collect::<String>(), "R7");
        assert!((boxes[1].1.stations[0] - boxes[0].1.stations[1] - 20.0 * FOOT).abs() < 1e-9);
        // 28 on 58 ft: 20 + 15 + 20 = 55 does not leave 2 ft; 10 apart does.
        let (boxes, scale) = designator("28", 58.0 * FOOT, 0.0).unwrap();
        assert!(scale == 1.0 && (boxes[1].1.offsets[0] - boxes[0].1.offsets[1] - 10.0 * FOOT).abs() < 1e-9);
        // And on 40 ft it is made smaller.
        let (boxes, scale) = designator("28", 40.0 * FOOT, 0.0).unwrap();
        assert!(scale < 1.0 && (boxes[1].1.offsets[1] - 18.0 * FOOT).abs() < 1e-9);
        assert!(designator("XX", 100.0, 0.0).is_err());
        for c in "0123456789LCR".chars() {
            let (width, strokes) = character(c).unwrap();
            for quad in strokes {
                // In the box, and anticlockwise.
                assert!(quad.iter().all(|p| p[0] >= 0.0 && p[0] <= width && p[1] >= 0.0 && p[1] <= 63.0), "{c}");
                assert!(crate::airport::area(&quad) > 0.0, "{c}: {quad:?}");
            }
        }
    }
}
