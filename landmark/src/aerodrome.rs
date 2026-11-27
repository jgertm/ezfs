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
//! 2. `sheet`: the pavement and the paint on it, as flat shapes
//!    (`paint`), drawn by the terrain's shader on the ground itself.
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
//!   are put there instead: measured.
//! - Taxiway centreline: yellow, 6 in wide, along the mapped line:
//!   paragraph 4.2.5.
//! - Holding position, pattern A: across the taxiway at the mapped
//!   place, two solid lines on the side away from the runway and two
//!   broken ones towards it, lines and spaces each 12 in where there
//!   is a control tower and 6 in where there is none, the dashes 3 ft
//!   long and as far apart, one of them on the centreline: paragraph
//!   3.3.4 and figure A-13.
//!
//! **Lights** are placed, for a later stage to draw at night, after
//! FAA AC 150/5340-30J, "Design and Installation Details for Airport
//! Visual Aids": edge lights no more than 200 ft apart and 10 ft
//! outside the runway's edges, white, and yellow towards whoever is on
//! the last 2,000 ft (or half) of an instrument runway; threshold
//! lights in two groups in a line 10 ft outside the threshold, green
//! towards the approach and red towards the runway; runway end
//! identifier lights 40 ft outside each edge in line with the
//! threshold; a glide slope indicator's boxes across from where its
//! path through the record's crossing height meets the runway, the
//! nearest 50 ft outside the edge. Those places are rules, every one,
//! written from the circular as remembered and not checked against a
//! survey: nothing is drawn from them yet.
//!
//! **Buildings.** Walls stand on the mapped outline from `EMBED` below
//! the ground the lidar has around them to the eave the lidar has, and
//! the roof is the shape the lidar's returns fit (`airport::RoofKind`):
//! level, sloping, gabled or arched. Where none fits, the building is
//! its outline up to one height with a level roof, the height nine
//! tenths of its roof are below; a finer roof is drawn only where a
//! shape fits. A building whose outline is not nearly a rectangle gets
//! a level roof too, half way between its eave and its top.
//! A hangar is taken to be painted metal with a metal roof, anything
//! else concrete with a membrane roof: rules, with no source but that
//! they are common.

use std::collections::HashMap;

use glam::{DVec2, DVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::airport::{Airport, Building, Line, RoofKind, Runway};
use crate::faa::FOOT;
use crate::girder::{Basis, EMBED, Sourced};
use crate::index::left_out;
use crate::mesh::{self, Model, Ring, Sweep, Template, TemplateVertex, material};
use crate::paint::{self, Shape, Sheet};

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
pub struct BuildingPlan {
    /// The OpenStreetMap way.
    pub way: i64,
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
}

/// A thing on a pole: a wind cone or the beacon.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PolePlan {
    /// `windsock` or `beacon`.
    pub kind: String,
    pub xy: [f64; 2],
    pub ground: Sourced<f64>,
    pub top: Sourced<f64>,
    /// The pole's radius, m.
    pub radius: Sourced<f64>,
}

/// A light placed by rule, for when lights are drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LightPlan {
    /// `runway_edge`, `threshold`, `runway_end`, `runway_end_identifier`,
    /// `glide_slope_indicator`, `beacon`.
    pub kind: String,
    /// The runway or runway end it belongs to.
    pub runway: Option<String>,
    pub xy: [f64; 2],
    pub colour: String,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub format: u32,
    pub name: String,
    pub attribution: Vec<String>,
    /// The surface of the pavement: `paint::kind`.
    pub surface: Sourced<u8>,
    pub runways: Vec<RunwayPlan>,
    /// The width of the taxiways' centrelines, m.
    pub taxiway_line: Sourced<f64>,
    pub holds: Vec<HoldPlan>,
    pub buildings: Vec<BuildingPlan>,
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
            let points = (0..).map(|n| threshold - 50.0 * FOOT - n as f64 * spacing).take_while(|at| *at > -before + 2.0).collect();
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

fn lights(airport: &Airport, runways: &[RunwayPlan]) -> Vec<LightPlan> {
    let mut out = Vec::new();
    let mut light = |kind: &str, runway: &str, xy: DVec2, colour: &str, source: String| {
        out.push(LightPlan { kind: kind.into(), runway: Some(runway.into()), xy: xy.to_array(), colour: colour.into(), source });
    };
    for (runway, plan) in airport.runways.iter().zip(runways) {
        let line = runway.line();
        let half = plan.width.value / 2.0;
        if runway.edge_lights.is_some() {
            // No more than 200 ft apart, the same on both sides.
            let spaces = (line.length / (200.0 * FOOT)).ceil();
            let instrument = plan.ends.iter().any(|e| e.category.value != "visual");
            let caution = (2000.0 * FOOT).min(line.length / 2.0);
            for n in 0..=spaces as usize {
                let station = line.length * n as f64 / spaces;
                for side in [-1.0, 1.0] {
                    // Yellow towards whoever is on the last of the runway.
                    let colour = match (instrument, station < caution, station > line.length - caution) {
                        (true, true, false) => "white, yellow towards the far end",
                        (true, false, true) => "white, yellow towards the near end",
                        _ => "white",
                    };
                    light("runway_edge", &runway.id, line.at(station, side * (half + 10.0 * FOOT)), colour, format!("after {LIGHTING}: rule"));
                }
            }
            // Threshold and end lights: six across on a visual runway,
            // eight on an instrument one, in two groups.
            for (n, end) in runway.ends.iter().enumerate() {
                let from_end = if n == 0 { line } else { line.reversed() };
                let count = if plan.ends[n].category.value == "visual" { 3 } else { 4 };
                for k in 0..count {
                    for side in [-1.0, 1.0] {
                        let offset = side * (half - k as f64 * 10.0 * FOOT);
                        light("threshold", &end.id, from_end.at(plan.ends[n].threshold.value - 10.0 * FOOT, offset), "green towards the approach, red towards the runway", format!("after {LIGHTING}: rule"));
                    }
                }
            }
        }
        for (n, end) in runway.ends.iter().enumerate() {
            let from_end = if n == 0 { line } else { line.reversed() };
            let threshold = plan.ends[n].threshold.value;
            if end.end_identifier_lights {
                for side in [-1.0, 1.0] {
                    light("runway_end_identifier", &end.id, from_end.at(threshold, side * (half + 40.0 * FOOT)), "white, flashing", format!("after {LIGHTING}: rule"));
                }
            }
            if let (Some(code), Some(angle), Some(height)) = (&end.glide_slope_indicator, end.glide_angle, end.threshold_crossing_height) {
                // Where a path of that angle through that height over
                // the threshold meets the runway. The boxes stand
                // across from there: the nearest 50 ft outside the
                // edge, the others 20 to 30 ft apart beyond.
                let station = threshold + height / angle.to_radians().tan();
                let boxes = code.chars().find_map(|c| c.to_digit(10)).unwrap_or(2);
                let side = if code.ends_with('R') { 1.0 } else { -1.0 };
                for k in 0..boxes {
                    let offset = side * (half + 50.0 * FOOT + k as f64 * 25.0 * FOOT);
                    light("glide_slope_indicator", &end.id, from_end.at(station, offset), "white above the path, red below", format!("the record's angle and crossing height; after {LIGHTING}: rule"));
                }
            }
        }
    }
    for l in &airport.lights {
        if let (true, Some(xy)) = (l.kind == "beacon", l.xy) {
            out.push(LightPlan { kind: "beacon".into(), runway: None, xy, colour: l.colour.clone().unwrap_or_default(), source: l.source.clone() });
        }
    }
    out
}

pub fn plan(airport: &Airport) -> Result<Plan, String> {
    let runways = airport
        .runways
        .iter()
        .map(|runway| {
            // The published width, unless the lidar's pavement is
            // narrower: markings are laid out on what is there.
            let width = match &runway.surveyed {
                Some(s) if s.width < runway.width - 0.5 => measured(s.width, "the pavement's width in the lidar"),
                _ => inventory(runway.width, "the record's width"),
            };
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
    let holds = airport
        .holding_positions
        .iter()
        .filter_map(|hold| {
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
        .collect();

    let buildings = airport
        .buildings
        .iter()
        .filter_map(|b| {
            let (roof, ground) = (b.roof.as_ref()?, b.ground?);
            let lidar = "returns classified as building inside the mapped outline";
            let hangar = b.kind == "hangar";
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
                kind: b.kind.clone(),
                ground: measured(ground, "ground returns within 3 m of the outline"),
                eave: measured(eave.max(ground + 1.0), source),
                top: measured(top.max(ground + 1.0), source),
                roof: measured(roof.kind, lidar),
                walls: rule(if hangar { material::PAINTED_METAL } else { material::CONCRETE }, "a hangar is of painted metal, another building of concrete"),
                roofing: rule(if hangar { material::PAINTED_METAL } else { material::ROOFING }, "a hangar's roof is of metal, another's a membrane"),
                rectangular: filled > 0.9,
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
            (kind, None, ..) => not_made.push(format!("{kind}: {} says there is one; no source says where", object.source)),
            (kind, ..) => not_made.push(format!("{kind} ({}): the lidar has nothing standing there", object.source)),
        }
    }
    if !airport.fences.is_empty() {
        not_made.push(format!("{} fences as mapped: chain link is neither a wall nor nothing, and there is no material for it", airport.fences.len()));
    }
    if !airport.parking_positions.is_empty() {
        not_made.push(format!("{} tie-downs as mapped: the map has their places and not which way their marks lie", airport.parking_positions.len()));
    }
    for b in airport.buildings.iter().filter(|b| b.roof.is_none() || b.ground.is_none()) {
        not_made.push(format!("building, way {}: too few returns classified as building inside its outline", b.way));
    }
    not_made.push("taxiway edge lines, the marks of tie-downs, signs painted on the pavement: no source has them".into());

    let concrete = airport.runways.iter().any(|r| r.surface.starts_with("CONC"));
    Ok(Plan {
        format: FORMAT,
        name: airport.name.clone(),
        attribution: airport.attribution.clone(),
        surface: inventory(if concrete { paint::kind::CONCRETE } else { paint::kind::ASPHALT }, "the record's surface for the runway, taken for all the pavement: lidar does not tell asphalt from concrete"),
        lights: lights(airport, &runways),
        runways,
        taxiway_line: rule(0.5 * FOOT, &format!("{AC}, 4.2.5.1")),
        holds,
        buildings,
        poles,
        not_made,
    })
}

// ---------------------------------------------------------------------
// The sheet.

/// The quadrilateral of a bar in a runway end's frame.
fn bar_shape(line: &Line, bar: &Bar, kind: u8) -> Shape {
    let at = |s: f64, o: f64| line.at(s, o).as_vec2();
    let [s0, s1] = bar.stations;
    let [o0, o1] = bar.offsets;
    // Anticlockwise seen from above: the right of the line is clockwise
    // from its direction.
    Shape::quad([at(s0, o1), at(s1, o1), at(s1, o0), at(s0, o0)], kind)
}

/// A straight stripe from `a` to `b`, `width` wide.
fn stripe(a: DVec2, b: DVec2, width: f64, kind: u8) -> Shape {
    let left = DVec2::new(-(b - a).y, (b - a).x).normalize_or_zero() * width / 2.0;
    Shape::quad([(a - left).as_vec2(), (b - left).as_vec2(), (b + left).as_vec2(), (a + left).as_vec2()], kind)
}

/// The triangles of a paved area. A side of a triangle is soft where it
/// is a piece of the outline or of a hole.
fn paved(area: &crate::airport::Pavement, kind: u8) -> Result<Vec<Shape>, String> {
    let rings: Vec<&Vec<[f64; 2]>> = std::iter::once(&area.outline).chain(&area.holes).collect();
    let mut coordinates = Vec::new();
    let mut holes = Vec::new();
    // For each corner, its ring and the corners before and after it there.
    let mut ring_of = Vec::new();
    for (r, ring) in rings.iter().enumerate() {
        let first = coordinates.len() / 2;
        if r > 0 {
            holes.push(first);
        }
        for (n, p) in ring.iter().enumerate() {
            coordinates.extend([p[0], p[1]]);
            ring_of.push((first + (n + 1) % ring.len(), first + (n + ring.len() - 1) % ring.len()));
        }
    }
    let triangles = earcutr::earcut(&coordinates, &holes, 2).map_err(|e| format!("triangulating the pavement: {e:?}"))?;
    let corner = |n: usize| Vec2::new(coordinates[2 * n] as f32, coordinates[2 * n + 1] as f32);
    let edge = |a: usize, b: usize| ring_of[a].0 == b || ring_of[a].1 == b;
    Ok(triangles
        .chunks(3)
        .filter_map(|t| {
            let [mut a, b, mut c] = [t[0], t[1], t[2]];
            let area = (corner(b) - corner(a)).perp_dot(corner(c) - corner(a));
            if area == 0.0 {
                return None;
            }
            if area < 0.0 {
                std::mem::swap(&mut a, &mut c);
            }
            Some(Shape::triangle([corner(a), corner(b), corner(c)], kind, [edge(a, b), edge(b, c), edge(c, a)]))
        })
        .collect())
}

/// A paved area with its outline and holes straightened to `tolerance`
/// and what that leaves too small to show left out: a hole, or the
/// whole area, less than four tolerances square.
fn straightened(area: &crate::airport::Pavement, tolerance: f64) -> Option<crate::airport::Pavement> {
    let ring = |points: &Vec<[f64; 2]>| -> Option<Vec<[f64; 2]>> {
        let simple: Vec<[f64; 2]> = crate::airport::simplified(&points.iter().map(|p| DVec2::from_array(*p)).collect::<Vec<_>>(), tolerance).iter().map(|p| p.to_array()).collect();
        (simple.len() >= 3 && crate::airport::area(&simple).abs() >= 16.0 * tolerance * tolerance).then_some(simple)
    };
    Some(crate::airport::Pavement { outline: ring(&area.outline)?, holes: area.holes.iter().filter_map(ring).collect() })
}

pub fn sheet(airport: &Airport, plan: &Plan) -> Result<Sheet, String> {
    use paint::kind::{WHITE, YELLOW};
    let mut shapes = Vec::new();
    // The pavement, once for each tolerance: the two finest levels
    // take it as traced, each level above its own (`paint::tolerance`).
    for area in &airport.pavement {
        shapes.extend(paved(area, plan.surface.value)?.into_iter().map(|shape| Shape { levels: 0b00011, ..shape }));
        for level in 2..=paint::LEVELS {
            if let Some(coarse) = straightened(area, paint::tolerance(level)) {
                shapes.extend(paved(&coarse, plan.surface.value)?.into_iter().map(|shape| Shape { levels: 1 << level, ..shape }));
            }
        }
    }
    let paved_shapes = shapes.len();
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
                        let at = |s: f64, o: f64| line.at(s, side * o).as_vec2();
                        let corners = [at(point, 0.0), at(point - half, half), at(point - half - w, half), at(point - w, 0.0)];
                        // Mirrored, the corners run the other way round.
                        let corners = if side > 0.0 { [corners[3], corners[2], corners[1], corners[0]] } else { corners };
                        shapes.push(Shape::quad(corners, YELLOW));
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
                    let corners = quad.map(|[x, y]| line.at(at.stations[0] + y * scale, at.offsets[0] + x * scale).as_vec2());
                    shapes.push(Shape::quad(corners, WHITE));
                }
            }
        }
    }
    // Paint is left out of the lists whose samples are too large to
    // show it: those whose tolerance is more than its longer side.
    for shape in &mut shapes[paved_shapes..] {
        let longer = (shape.corners[1] - shape.corners[0]).length().max((shape.corners[2] - shape.corners[1]).length()) as f64;
        shape.levels = (0..=paint::LEVELS).filter(|&level| paint::tolerance(level) <= longer).fold(0, |bits, level| bits | 1 << level);
    }
    // Anticlockwise, every one: `Shape::cover` takes the inside to be
    // on the left.
    for shape in &shapes {
        let [a, b, c, d] = shape.corners;
        if (b - a).perp_dot(c - a) + (c - a).perp_dot(d - a) < 0.0 {
            return Err(format!("a shape of kind {} runs clockwise", shape.kind));
        }
    }
    Ok(Sheet { plan: airport.plan, shapes })
}

// ---------------------------------------------------------------------
// The model.

/// A cross-section in metres: corners clockwise in (right, up), which
/// is anticlockwise for someone the sweep comes towards, each side with
/// its material; and whether the last corner joins the first.
struct Profile {
    corners: Vec<[f64; 2]>,
    materials: Vec<u8>,
    closed: bool,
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
            for (corner, across) in [(a, around), (b, around + length)] {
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

    /// A prism on an outline, anticlockwise in the plan, from `bottom`
    /// to `top`, with a level lid.
    fn prism(&mut self, outline: &[[f64; 2]], bottom: f64, top: f64, walls: u8, lid: u8) -> Result<(), String> {
        let plan = &self.airport.plan;
        let centre = outline.iter().fold(DVec2::ZERO, |sum, p| sum + DVec2::from_array(*p)) / outline.len() as f64;
        // Seen from above with north as the profile's right and east
        // as its up, an anticlockwise outline runs clockwise.
        let corners = |points: &[[f64; 2]]| points.iter().map(|p| [p[1] - centre.y, p[0] - centre.x]).collect::<Vec<_>>();
        let (north, east) = (plan.north().as_vec3(), plan.east().as_vec3());
        let places = [(self.local(centre, bottom), 0.0), (self.local(centre, top), (top - bottom) as f32)];
        self.sweep(&Profile { corners: corners(outline), materials: vec![walls; outline.len()], closed: true }, &places, north, east, false);
        // The lid, a fan for each of its triangles.
        let flat: Vec<f64> = outline.iter().flatten().copied().collect();
        let triangles = earcutr::earcut(&flat, &[], 2).map_err(|e| format!("triangulating a roof: {e:?}"))?;
        for t in triangles.chunks(3) {
            let mut points = [outline[t[0]], outline[t[1]], outline[t[2]]];
            let (a, b, c) = (DVec2::from_array(points[0]), DVec2::from_array(points[1]), DVec2::from_array(points[2]));
            if (b - a).perp_dot(c - a) < 0.0 {
                points.swap(1, 2);
            }
            let middle = (a + b + c) / 3.0;
            let profile = Profile { corners: points.iter().map(|p| [p[1] - middle.y, p[0] - middle.x]).collect(), materials: vec![lid; 3], closed: true };
            let (lo, hi) = profile.corners.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(lo, hi), c| ([lo[0].min(c[0]), lo[1].min(c[1])], [hi[0].max(c[0]), hi[1].max(c[1])]));
            let offset = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
            let half = [((hi[0] - lo[0]) / 2.0).max(1e-3) as f32, ((hi[1] - lo[1]) / 2.0).max(1e-3) as f32];
            let mut template = Template::default();
            for (n, c) in profile.corners.iter().enumerate() {
                template.vertices.push(TemplateVertex {
                    u: ((c[0] - offset[0]) / half[0] as f64) as f32,
                    v: ((c[1] - offset[1]) / half[1] as f64) as f32,
                    normal: [0.0, 0.0, 1.0],
                    material: lid,
                    light: 1.0,
                    across: 0.0,
                });
                template.edges.push([n as u16, ((n + 1) % 3) as u16]);
            }
            let at = self.local(middle, top) + north * offset[0] as f32 + east * offset[1] as f32;
            let ring = |half| Ring { anchor: at, right: north, up: east, half, along: (top - bottom) as f32, light: 1.0, shape: Vec::new(), sky: Vec::new() };
            let t = self.template(template);
            self.sweeps.push(Sweep { template: t, reach: (top - bottom) as f32 / 2.0, rings: vec![ring(half), ring([0.0, 0.0])] });
        }
        Ok(())
    }

    fn building(&mut self, building: &Building, plan: &BuildingPlan, tolerance: f64) -> Result<(), String> {
        let bottom = plan.ground.value - EMBED;
        let (eave, top) = (plan.eave.value, plan.top.value);
        let (walls, roofing) = (plan.walls.value, plan.roofing.value);
        let (centre, axis) = (DVec2::from_array(building.centre), DVec2::from_array(building.axis));
        let [long, wide] = building.half;
        // A roof that rises less than the tolerance is level, half way up.
        let kind = if top - eave <= tolerance { RoofKind::Flat } else { plan.roof.value };
        let level = (eave + top) / 2.0;
        if !plan.rectangular && tolerance < 2.0 * long {
            // An outline that is no rectangle gets a level roof: its
            // eave where the lidar's heights follow, half way up
            // otherwise.
            self.prism(&building.outline, bottom, level, walls, roofing)?;
        } else {
            let profile = |corners: Vec<[f64; 2]>| {
                let sides = corners.len() - 1;
                Profile { materials: (0..sides).map(|n| if n == 0 || n == sides - 1 { walls } else { roofing }).collect(), corners, closed: false }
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
        self.sweep(&Profile { corners, materials: vec![material; sides], closed: true }, &places, plan.north().as_vec3(), plan.east().as_vec3(), true);
    }
}

/// What stands on the airport, at a tolerance.
pub fn model(airport: &Airport, plan: &Plan, tolerance: f64) -> Result<Model, String> {
    let origin = airport.position([0.0, 0.0], airport.elevation);
    let mut maker = Maker { airport, origin, templates: Vec::new(), known: HashMap::new(), sweeps: Vec::new() };
    for building_plan in &plan.buildings {
        let building = airport.buildings.iter().find(|b| b.way == building_plan.way).ok_or("a planned building is not in the description")?;
        let height = building_plan.top.value - building_plan.ground.value;
        if (2.0 * building.half[0]).max(height) < left_out(tolerance) {
            continue;
        }
        maker.building(building, building_plan, tolerance)?;
    }
    for pole in &plan.poles {
        let xy = DVec2::from_array(pole.xy);
        let (ground, top, radius) = (pole.ground.value, pole.top.value, pole.radius.value);
        if 2.0 * radius < left_out(tolerance) {
            continue;
        }
        if pole.kind == "windsock" {
            // The cone is 8 ft of fabric on an 18 in ring (FAA AC
            // 150/5345-27, size 1), drawn hanging level to the east
            // until there is wind to draw it in: a block.
            let cone = 8.0 * FOOT;
            maker.pole(xy, ground - EMBED, top - 0.25, radius, tolerance, material::GALVANIZED_STEEL);
            maker.block(xy + DVec2::X * (cone / 2.0 + radius), DVec2::X, [cone / 2.0, 0.2], top - 0.5, top, material::WINDSOCK, material::WINDSOCK);
        } else {
            // The beacon: a drum 0.9 m across on its pole.
            maker.pole(xy, ground - EMBED, top - 0.9, radius, tolerance, material::GALVANIZED_STEEL);
            maker.pole(xy, top - 0.9, top, 0.45, tolerance, material::PAINTED_STEEL);
        }
    }
    Ok(Model { origin, tolerance: tolerance as f32, lines: Vec::new(), templates: maker.templates, sweeps: maker.sweeps }.rounded())
}

/// A box that holds the model at every level and the sheet: its middle
/// and three half-axes, east, north and up.
pub fn bounds(airport: &Airport, sheet: &Sheet, finest: &mesh::Mesh) -> (DVec3, [DVec3; 3]) {
    let plan = &airport.plan;
    let mut low = DVec3::splat(f64::INFINITY);
    let mut high = DVec3::splat(f64::NEG_INFINITY);
    for vertex in &finest.vertices {
        let p = plan.of(finest.origin + vertex.position.as_dvec3());
        (low, high) = (low.min(p), high.max(p));
    }
    let [west, south, east, north] = sheet.bounds().map(|b| b as f64);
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
