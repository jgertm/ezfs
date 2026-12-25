//! An airport as measured: its runways as the aviation authority
//! publishes them, its pavement as a lidar survey has it, its taxiways,
//! buildings and fixed objects as mapped and as surveyed.
//! `<name>.airport.json`, written by `surveyor airport` from an
//! authority's record (`faa`), OpenStreetMap and lidar. It is what the
//! airport's model is made from (`aerodrome`), and it holds nothing of
//! the model: no markings but those seen, no lights but those a source
//! names, no guesses.
//!
//! An airport may also be made from its record alone, by `surveyor
//! record-airport`, where there is no survey of it yet: its runways as
//! published, each paved runway's pavement the rectangle of its ends
//! and width, the lights the record names, and nothing else; its
//! `sources` have no map or lidar. README, Landmarks, "Airports".
//!
//! # Frames
//!
//! - **Positions** given as three numbers are metres in WGS 84's
//!   earth-centred axes (ITRF2014 at epoch 2010.0), as everywhere.
//! - **Plan coordinates**, two numbers, are metres east and north in the
//!   airport's `plan` (`crate::plan`): an exact rotation of the
//!   earth-centred axes about the point of the ellipsoid under the
//!   airport's reference point, not a map projection.
//! - **Heights** are above the WGS 84 ellipsoid, m. Sea level is
//!   elsewhere (`terrain::geoid`).
//! - A runway's **station** is metres along the line from its first end
//!   to its second, level, and an **offset** metres to the right of
//!   that line for someone looking along it.
//!
//! # What each source is taken for
//!
//! | | From | |
//! |---|---|---|
//! | Runway ends, length, width, surface, kind of markings, lights | the authority's record | surveyed to its standard; positions to centimetres |
//! | Where the pavement is | lidar: ground that sends back as little of the pulse as the runway does, joined to the runway | 0.25 m |
//! | How light the pavement is | lidar: how strongly it sends the pulse back, against a runway whose surface the record has | 2 m |
//! | The runway's edges and its heights | lidar, every `step` metres | 0.25 m and centimetres |
//! | Paint on the runway's centreline | lidar: paint with glass beads sends back more than asphalt | 0.5 m along |
//! | Taxiway centrelines and names, aprons, holding positions, tie-downs, fences, the beacon, wind cones | OpenStreetMap | a metre or two |
//! | Building outlines | OpenStreetMap | a metre |
//! | Building heights and roofs | lidar: returns classified as building inside the outline | centimetres |
//!
//! The record and the lidar are in the public domain; whatever comes
//! from OpenStreetMap makes the file a database under its Open Database
//! License (`attribution`). Mapped aprons and taxiways can contribute to pavement.
//! `runways`, `elevation` and
//! `reference` hold nothing of OpenStreetMap's but `runways[].mapped`.

use std::collections::HashMap;

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::faa::Facility;
use crate::plan::Plan;

pub const FORMAT: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OsmSource {
    /// When the OpenStreetMap file was cut.
    pub snapshot: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LidarSource {
    pub survey: String,
    /// The coordinate system its files name.
    pub crs: String,
    /// How many returns the airport was measured from.
    pub returns: u64,
    /// The side of the cells they were sorted into, m.
    pub cell: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sources {
    /// The authority's record: `faa.cycle` says which.
    pub record: String,
    /// The map and the survey the airport was measured from: neither
    /// for an airport made from its record alone, whose
    /// file then has no `osm` or `lidar`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub osm: Option<OsmSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lidar: Option<LidarSource>,
}

/// One end of a runway, as the authority has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunwayEnd {
    /// Its designator: `31`, `09L`.
    pub id: String,
    /// The middle of the runway's end, on its surface, ECEF.
    pub position: [f64; 3],
    pub xy: [f64; 2],
    /// Its height above the ellipsoid, m.
    pub height: f64,
    /// How far along the runway the landing threshold is from this end, m.
    pub displaced: f64,
    /// The true bearing of the runway from this end, degrees, as the
    /// record rounds it.
    pub true_alignment: Option<f64>,
    /// The record's code for the markings: `BSC` basic, `NPI`
    /// non-precision instrument, `PIR` precision instrument, `NSTD`
    /// non-standard, `NONE`.
    pub markings: String,
    /// The visual glide slope indicator's code (`P2L`: a PAPI of two
    /// lights on the left), its angle, degrees, and the height at which
    /// it brings an eye over the threshold, m.
    pub glide_slope_indicator: Option<String>,
    pub glide_angle: Option<f64>,
    pub threshold_crossing_height: Option<f64>,
    /// Whether it has runway end identifier lights.
    pub end_identifier_lights: bool,
    /// The record's code for approach lights, if any.
    pub approach_lights: Option<String>,
    pub right_traffic: bool,
}

/// The runway across one station, as the lidar has it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunwaySection {
    pub station: f64,
    /// The offsets of the pavement's edges either side: negative, then
    /// positive. `None` where the pavement runs on past 1.5 times the
    /// published half width, as where a taxiway joins.
    pub left: Option<f64>,
    pub right: Option<f64>,
    /// The height of the ground on the line, m; `None` without returns.
    pub height: Option<f64>,
}

/// A runway in the lidar: sections every `step` metres along the line
/// between the published ends, from where the pavement on that line
/// begins to where it ends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunwaySurvey {
    pub step: f64,
    pub sections: Vec<RunwaySection>,
    /// The stations where pavement begins and ends on the line: before
    /// 0 and after the length where a blast pad, a stopway or a taxiway
    /// runs on.
    pub pavement: [f64; 2],
    /// The median width between the edges, and the median offset of
    /// their middle from the line, m.
    pub width: f64,
    pub offset: f64,
    /// Paint on the line, as stations from and to: the centreline's
    /// stripes, whatever of a designator lies on the line, and the bars
    /// across it.
    pub paint: Vec<[f64; 2]>,
    /// Bars of paint right across the runway, by the station of their
    /// middles: threshold bars.
    pub bars: Vec<f64>,
    /// The share of the sections between the ends that have paint
    /// within a metre of both edges of the pavement: near 1 where the
    /// runway has side stripes.
    pub edge_paint: f64,
}

/// The runway as OpenStreetMap has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MappedRunway {
    pub way: i64,
    /// The way's two ends, in the order of `Runway::ends`.
    pub ends: [[f64; 2]; 2],
    /// Its `width` tag, m.
    pub width: Option<f64>,
    pub surface: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Runway {
    /// `13/31`.
    pub id: String,
    /// Published length and width, m.
    pub length: f64,
    pub width: f64,
    /// The record's surface code: `ASPH`, `CONC`, `TURF`, ...
    pub surface: String,
    /// The record's code for edge lights: `HIGH`, `MED`, `LOW`, or none.
    pub edge_lights: Option<String>,
    pub ends: [RunwayEnd; 2],
    pub surveyed: Option<RunwaySurvey>,
    pub mapped: Option<MappedRunway>,
}

/// A paved area: an outline and the holes in it, plan coordinates,
/// traced from the lidar to within `Airport::pavement_tolerance`. The
/// outline runs anticlockwise seen from above and the holes clockwise.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pavement {
    pub outline: Vec<[f64; 2]>,
    pub holes: Vec<Vec<[f64; 2]>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaxiwayKind {
    /// Part of the movement area.
    Taxiway,
    /// A way between parked aircraft or hangars.
    Taxilane,
}

/// A taxiway's centreline as mapped.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Taxiway {
    /// The OpenStreetMap way.
    pub way: i64,
    pub kind: TaxiwayKind,
    /// Its name: `Z`, `Y1`.
    pub name: Option<String>,
    pub line: Vec<[f64; 2]>,
    /// The median width of the pavement across the line, m, where the
    /// lidar's pavement has an edge within 30 m either side of it for
    /// most of its length: `None` on an apron.
    pub width: Option<f64>,
    /// How far the middle of that pavement is to the right of the
    /// mapped line, m, the median.
    pub offset: Option<f64>,
}

/// A place where aircraft hold short of a runway, as mapped.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HoldingPosition {
    pub node: i64,
    pub xy: [f64; 2],
    /// The taxiway it is on, as an index into `taxiways`, and the
    /// runway it is nearest, into `runways`.
    pub taxiway: Option<usize>,
    pub runway: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoofKind {
    /// Level to within the survey's noise.
    Flat,
    /// One plane, sloping.
    Shed,
    /// Two planes meeting at a ridge along the longer axis.
    Gable,
    /// Curved across the longer axis: an arch or a barrel.
    Arched,
    /// None of those fits: `Roof::misfit` says how badly the best did.
    Other,
}

/// A building's roof as the lidar has it, in the building's own axes:
/// `axis` along its longer side.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Roof {
    pub kind: RoofKind,
    /// The height of the roof's edge and of its highest line, m above
    /// the ellipsoid. For a shed, the low and the high edge.
    pub eave: f64,
    pub top: f64,
    /// For a shed, the unit vector towards its high edge in the
    /// building's own axes: along `axis`, and across it to the left.
    pub rise: Option<[f64; 2]>,
    /// How far the returns are from the shape, m, root mean square.
    pub misfit: f64,
    /// How many returns it was fitted to.
    pub returns: u32,
    /// For a roof that is none of the shapes, the heights themselves.
    pub heights: Option<RoofHeights>,
}

/// A roof's heights in squares laid along the building's axes: the
/// square `(column, row)` reaches from `-half + (column, row) * cell`
/// along the axis and across it (the axis turned a quarter to the
/// left).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoofHeights {
    /// A square's side, m.
    pub cell: f64,
    pub columns: usize,
    pub rows: usize,
    /// By rows: the median height of the building's returns in each
    /// square, m above the ellipsoid; `None` for a square with none,
    /// outside the building's outline.
    pub heights: Vec<Option<f64>>,
}

/// One level roof of a building of several, as the lidar has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Terrace {
    /// Its outline, anticlockwise, and its holes, clockwise. Round a roof
    /// and every higher one that stands on it.
    pub rings: Vec<Vec<[f64; 2]>>,
    /// The roof it stands on, or the ground, and its own height, m above
    /// the ellipsoid.
    pub bottom: f64,
    pub top: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Building {
    /// The OpenStreetMap way, or the multipolygon relation (`relation`).
    pub way: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub relation: bool,
    /// What the map calls it: `hangar`, `terminal`, `tower`, `yes`.
    pub kind: String,
    pub name: Option<String>,
    /// Its outline as mapped, anticlockwise, the first point not repeated.
    pub outline: Vec<[f64; 2]>,
    /// Its courtyards as mapped, clockwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<Vec<[f64; 2]>>,
    /// Its roofs one above another, the lowest first, where the building is
    /// large and its roof is none of the simple shapes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terraces: Vec<Terrace>,
    /// The rectangle that best holds the outline: its middle, the unit
    /// vector along its longer side, and half its length and width, m.
    pub centre: [f64; 2],
    pub axis: [f64; 2],
    pub half: [f64; 2],
    /// The height of the ground around it, m: the median of the ground
    /// returns within 3 m of the outline.
    pub ground: Option<f64>,
    /// `None` where the survey has too few returns classified as
    /// building inside the outline.
    pub roof: Option<Roof>,
    /// Measured without building-class labels in this survey.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unclassified_roof: bool,
    /// How far the lidar's building lies from the mapped outline, m,
    /// east and north: the shift that best lays one on the other.
    pub shift: Option<[f64; 2]>,
    /// The map's own `height` tag, m.
    pub mapped_height: Option<f64>,
    /// For a mapped three-dimensional building part, the bottom of
    /// its walls above local ground. An omitted min_height means zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_base: Option<f64>,
    /// The cab at the top of a control tower on a shaft, as the lidar has
    /// it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crown: Option<Crown>,
}

/// The cab of a control tower, seen from above: a disc.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Crown {
    pub centre: [f64; 2],
    /// Of the disc with the area of the high returns, m; the shaft's where
    /// that is wider.
    pub radius: f64,
    /// The median height of its returns, m above the ellipsoid: its roof,
    /// without the aerials.
    pub top: f64,
}

/// A fixed object that is not a building.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Object {
    /// `windsock`, `beacon`, `segmented_circle`, `floodlight`.
    pub kind: String,
    /// `None` where a source says there is one and none says where.
    pub xy: Option<[f64; 2]>,
    /// The ground there and the highest return within 2 m, m.
    pub ground: Option<f64>,
    pub top: Option<f64>,
    /// Which source says so: `OpenStreetMap node 123`, `FAA NASR`.
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fence {
    pub way: i64,
    pub line: Vec<[f64; 2]>,
}

/// A light, or a system of lights, that a source names. Nothing here is
/// drawn at night yet; it is kept for when lights are.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Light {
    /// `runway_edge`, `runway_end_identifier`, `glide_slope_indicator`,
    /// `approach`, `beacon`, `wind_indicator`, `obstruction`.
    pub kind: String,
    /// The runway (`13/31`) or runway end (`31`) it belongs to.
    pub runway: Option<String>,
    /// Where it is, if a source says.
    pub xy: Option<[f64; 2]>,
    /// Its colours, where a source gives them: `white-green`.
    pub colour: Option<String>,
    /// The source's own words or code for it: `MED`, `P2L`, `SS-SR`.
    pub detail: String,
    pub source: String,
}

/// A stand, by the line that an aircraft's nose wheel follows to its stop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stand {
    /// The OpenStreetMap way.
    pub way: i64,
    /// Its number or letters, as mapped.
    pub name: Option<String>,
    /// The stop is the last.
    pub line: Vec<[f64; 2]>,
    /// The ground at the line's two ends, m above the ellipsoid.
    pub ground: [Option<f64>; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Airport {
    pub format: u32,
    pub name: String,
    /// The authority's identifier and the ICAO's: `PAO`, `KPAO`.
    pub ident: String,
    pub icao: Option<String>,
    /// Notices that must go with anything made from this file.
    pub attribution: Vec<String>,
    pub sources: Sources,
    pub plan: Plan,
    /// The airport reference point at the published elevation, ECEF.
    pub reference: [f64; 3],
    /// The published elevation, as a height above the ellipsoid, m.
    pub elevation: f64,
    /// The authority's record, as decoded.
    pub faa: Facility,
    pub runways: Vec<Runway>,
    pub pavement: Vec<Pavement>,
    /// How far the outlines of `pavement` may be from the edge the
    /// lidar's cells have, m.
    pub pavement_tolerance: f64,
    /// How light the pavement is, from how strongly it sends the lidar's
    /// pulse back; none without a survey.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<crate::pavement::Tone>,
    pub taxiways: Vec<Taxiway>,
    /// Aprons as mapped: outlines.
    pub aprons: Vec<Vec<[f64; 2]>>,
    pub holding_positions: Vec<HoldingPosition>,
    /// Tie-downs and stands as mapped.
    pub parking_positions: Vec<[f64; 2]>,
    /// The stands whose lead-in lines are mapped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stands: Vec<Stand>,
    /// The line of each jet bridge, as mapped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jet_bridges: Vec<Vec<[f64; 2]>>,
    pub buildings: Vec<Building>,
    pub objects: Vec<Object>,
    pub fences: Vec<Fence>,
    pub lights: Vec<Light>,
    /// The airport's outline as mapped.
    pub boundary: Option<Vec<[f64; 2]>>,
}

impl Airport {
    pub fn from_json(json: &str) -> Result<Airport, String> {
        let airport: Airport = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if airport.format != FORMAT {
            return Err(format!("airport format {}, not {FORMAT}", airport.format));
        }
        Ok(airport)
    }

    /// The position of plan coordinates at a height above the ellipsoid.
    pub fn position(&self, xy: [f64; 2], height: f64) -> DVec3 {
        self.plan.on_ellipsoid(DVec2::from_array(xy), height)
    }
}

/// The heights of an airport's runways in another survey, to hold the
/// first to: `<name>.heights.json`, written by `surveyor
/// airport-heights`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Heights {
    pub survey: String,
    pub crs: String,
    pub runways: Vec<RunwayHeights>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunwayHeights {
    pub id: String,
    /// At each of the description's sections between the runway's
    /// ends: its station; the median height above the ellipsoid of the
    /// ground returns within 2 m of the line there, m, `None` with
    /// fewer than five; and how many there were.
    pub sections: Vec<(f64, Option<f64>, u32)>,
}

impl Heights {
    pub fn from_json(json: &str) -> Result<Heights, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }
}

/// A runway's line in a plan: from its first end towards its second.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub start: DVec2,
    /// Unit vectors along the runway and to its right.
    pub along: DVec2,
    pub right: DVec2,
    pub length: f64,
}

impl Runway {
    /// The line between the published ends.
    pub fn line(&self) -> Line {
        let (a, b) = (DVec2::from_array(self.ends[0].xy), DVec2::from_array(self.ends[1].xy));
        let along = (b - a).normalize();
        Line { start: a, along, right: DVec2::new(along.y, -along.x), length: a.distance(b) }
    }
}

impl Line {
    pub fn at(&self, station: f64, offset: f64) -> DVec2 {
        self.start + self.along * station + self.right * offset
    }

    /// A point's station and offset.
    pub fn of(&self, p: DVec2) -> (f64, f64) {
        ((p - self.start).dot(self.along), (p - self.start).dot(self.right))
    }

    /// The same line seen from its other end.
    pub fn reversed(&self) -> Line {
        Line { start: self.at(self.length, 0.0), along: -self.along, right: -self.right, length: self.length }
    }
}

/// The outlines of the set cells of a grid of `columns` by `rows`
/// (`get` says which are set; any outside it are not), in cells from its
/// south-west corner: closed lines along the cells' sides with the set
/// cells on their left, so outer edges run anticlockwise and holes
/// clockwise.
pub fn borders(columns: usize, rows: usize, get: impl Fn(i64, i64) -> bool) -> Vec<Vec<(i64, i64)>> {
    // Each side of a set cell that faces an unset one, as a step from
    // one corner to the next with the cell on its left.
    let mut steps: HashMap<(i64, i64), Vec<(i64, i64)>> = HashMap::new();
    for row in 0..rows as i64 {
        for column in 0..columns as i64 {
            if !get(column, row) {
                continue;
            }
            let mut step = |from: (i64, i64), to: (i64, i64)| steps.entry(from).or_default().push(to);
            if !get(column, row - 1) {
                step((column, row), (column + 1, row));
            }
            if !get(column + 1, row) {
                step((column + 1, row), (column + 1, row + 1));
            }
            if !get(column, row + 1) {
                step((column + 1, row + 1), (column, row + 1));
            }
            if !get(column - 1, row) {
                step((column, row + 1), (column, row));
            }
        }
    }
    let mut starts: Vec<(i64, i64)> = steps.keys().copied().collect();
    starts.sort();
    let mut rings = Vec::new();
    for start in starts {
        while steps.get(&start).is_some_and(|to| !to.is_empty()) {
            let mut ring = vec![start];
            let (mut at, mut came) = (start, (0, 0));
            loop {
                let choices = steps.get_mut(&at).expect("a border closes");
                // Where two cells touch by a corner two borders cross:
                // turn left, which keeps each cell's border its own.
                let pick = (0..choices.len())
                    .max_by_key(|&n| {
                        let go = (choices[n].0 - at.0, choices[n].1 - at.1);
                        came.0 * go.1 - came.1 * go.0
                    })
                    .expect("a border closes");
                let next = choices.swap_remove(pick);
                came = (next.0 - at.0, next.1 - at.1);
                at = next;
                if at == start {
                    break;
                }
                ring.push(at);
            }
            rings.push(ring);
        }
    }
    rings
}

/// A closed line with the points left out that lie within `tolerance`
/// of the line through those kept: Douglas and Peucker's algorithm
/// ("Algorithms for the reduction of the number of points required to
/// represent a digitized line or its caricature", The Canadian
/// Cartographer 10(2), 1973), on the two halves of the ring between its
/// first point and the point farthest from it.
pub fn simplified(ring: &[DVec2], tolerance: f64) -> Vec<DVec2> {
    fn reduce(points: &[DVec2], tolerance: f64, out: &mut Vec<DVec2>) {
        let (a, b) = (points[0], points[points.len() - 1]);
        let chord = b - a;
        let distance = |p: DVec2| {
            if chord.length_squared() == 0.0 {
                p.distance(a)
            } else {
                let t = ((p - a).dot(chord) / chord.length_squared()).clamp(0.0, 1.0);
                p.distance(a + chord * t)
            }
        };
        let far = (1..points.len() - 1).max_by(|&m, &n| distance(points[m]).total_cmp(&distance(points[n])));
        match far {
            Some(n) if distance(points[n]) > tolerance => {
                reduce(&points[..=n], tolerance, out);
                reduce(&points[n..], tolerance, out);
            }
            _ => out.push(a),
        }
    }
    if ring.len() < 4 {
        return ring.to_vec();
    }
    let far = (1..ring.len()).max_by(|&m, &n| ring[m].distance(ring[0]).total_cmp(&ring[n].distance(ring[0]))).unwrap();
    let mut out = Vec::new();
    reduce(&ring[..=far], tolerance, &mut out);
    let mut back = ring[far..].to_vec();
    back.push(ring[0]);
    reduce(&back, tolerance, &mut out);
    out
}

// Whether a point is inside an outline is the plan's (`plan::inside`):
// most surveys ask it of a mapped outline, airport or not.
pub use crate::plan::inside;

/// The area an outline encloses, m²: positive anticlockwise.
pub fn area(outline: &[[f64; 2]]) -> f64 {
    (0..outline.len())
        .map(|n| {
            let (a, b) = (outline[n], outline[(n + 1) % outline.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

impl Pavement {
    pub fn contains(&self, p: DVec2) -> bool {
        inside(&self.outline, p) && !self.holes.iter().any(|hole| inside(hole, p))
    }

    pub fn area(&self) -> f64 {
        area(&self.outline) + self.holes.iter().map(|hole| area(hole)).sum::<f64>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_has_stations_and_offsets() {
        let end = |xy| RunwayEnd {
            id: String::new(),
            position: [0.0; 3],
            xy,
            height: 0.0,
            displaced: 0.0,
            true_alignment: None,
            markings: String::new(),
            glide_slope_indicator: None,
            glide_angle: None,
            threshold_crossing_height: None,
            end_identifier_lights: false,
            approach_lights: None,
            right_traffic: false,
        };
        let runway = Runway {
            id: "09/27".into(),
            length: 1000.0,
            width: 30.0,
            surface: "ASPH".into(),
            edge_lights: None,
            ends: [end([0.0, 0.0]), end([1000.0, 0.0])],
            surveyed: None,
            mapped: None,
        };
        let line = runway.line();
        // Heading east, the right is south.
        assert_eq!(line.at(100.0, 5.0), DVec2::new(100.0, -5.0));
        assert_eq!(line.of(DVec2::new(250.0, 10.0)), (250.0, -10.0));
        assert_eq!(line.reversed().of(DVec2::new(250.0, 10.0)), (750.0, 10.0));
    }

    #[test]
    fn outlines_have_insides_and_areas() {
        let square = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let hole = vec![[4.0, 4.0], [4.0, 6.0], [6.0, 6.0], [6.0, 4.0]];
        let paved = Pavement { outline: square, holes: vec![hole] };
        assert!(paved.contains(DVec2::new(1.0, 1.0)) && !paved.contains(DVec2::new(5.0, 5.0)) && !paved.contains(DVec2::new(11.0, 5.0)));
        assert_eq!(paved.area(), 96.0);
    }
}
