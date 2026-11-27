//! A girder bridge as measured: where its deck is, how wide and how
//! high, what was seen of its piers, what runs over it, and what its
//! inventory says of it. `<name>.bridge.json`, written by
//! `surveyor bridge` from OpenStreetMap, lidar and the National Bridge
//! Inventory. It is what a model of the bridge will be made from, and
//! it holds nothing of the model: no meshes, no guesses at what the
//! sources do not show.
//!
//! # Frames
//!
//! - **Positions** are metres in the earth-centred, earth-fixed axes of
//!   WGS 84 (ITRF2014 at epoch 2010.0), as everywhere in the simulator
//!   (`geodesy`). A bridge of a few kilometres is not flat: the earth
//!   falls away from a tangent plane by half a metre over 2.6 km.
//! - **The axis** is the line along the middle of the deck, on its
//!   surface: `sections[..].position`, in order.
//! - **Station** is distance along the axis, in metres, measured on the
//!   WGS 84 ellipsoid under it (so it is a horizontal distance, as
//!   surveyors and inventories give lengths, not one up and down the
//!   grades). Station 0 is where the deck begins and `length` where it
//!   ends; sections before and after are the road running up to it.
//!   Which end is the beginning is the direction of the first way the
//!   bridge was measured along (`sources.osm.ways[0]`).
//! - **Offset** is metres to the right of the axis for someone looking
//!   towards larger stations, level: along `along × up`, with `up` the
//!   ellipsoid's normal. Left is negative.
//! - **Heights**, where a field is one, are above the WGS 84 ellipsoid.
//!   `Bridge::frame` gives the axes at a station.
//!
//! # What is measured and what is not
//!
//! Every section says what it rests on (`basis`):
//!
//! - `surveyed`: the deck was in the lidar at this station. Its height
//!   is a fit to hundreds of returns and is as good as the survey, a
//!   few centimetres; its edges are good to a quarter of a metre.
//! - `interpolated`: no lidar had this station (lidar of a coast stops
//!   over open water). The axis is the mapped road, moved sideways by
//!   what the survey found at both ends of the hole; the height is the
//!   cubic that joins the surveyed heights and grades either side; the
//!   edges and crossfalls are carried across. `uncertainty` bounds the
//!   error of the height if the deck curves one way only across the
//!   hole, as over a crest: it then lies between the straight line
//!   joining the two sides and the grades carried on from them, and
//!   `uncertainty` is how far the further of those is from the cubic.
//!   Over a hole of some hundred metres that is a metre or more.
//! - `ground`: before and after the deck, the road on the ground. Only
//!   the height on the axis is given.
//! - `rule`: no survey had the deck here, or anywhere near: the height
//!   is a rule's. Only a deck made from the map has these
//!   (`crate::viaduct`); `uncertainty` is then zero, and means nothing.
//!
//! `barriers` and `markings` are what stands on the deck and what is
//! painted on it, where the lidar shows them: a barrier as returns a
//! few decimetres to two metres above the roadway in a narrow line
//! that runs on from section to section, a painted line as a line of
//! stronger returns from the roadway (paint with glass beads sends back
//! more of the pulse than asphalt). Lidar does not tell white from
//! yellow, nor concrete from steel.
//!
//! `piers` and `poles` are only those the lidar saw. A pier under the
//! middle of a wide, low deck is hidden from an aircraft, so a missing
//! pier means nothing: `inventory` says how many spans there are.
//!
//! # The file
//!
//! JSON, a `Bridge`, format 2 (format 1 had no `barriers`, no
//! `markings` and no `foot` or `tip` of a pole). Fields are documented on the types
//! below. A reader should refuse a `format` it does not know.

use geodesy::Geodetic;
use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::nbi;

pub const FORMAT: u32 = 2;

/// What a section's numbers rest on. See the module's notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Basis {
    Surveyed,
    Interpolated,
    Ground,
    /// No survey had this station, nor either side of it: the height is
    /// a rule's (`crate::viaduct`), a deck of the map that no lidar
    /// reaches.
    Rule,
}

/// What is beside the bridge at a station: the ground or the water the
/// lidar saw within 25 m of the deck's edges.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Beside {
    /// The median height of those returns above the ellipsoid, m. A
    /// water surface is as it was when surveyed, at whatever tide.
    pub height: f64,
    /// The share of them classified as water, 0 to 1.
    pub water: f64,
}

/// The deck across the axis at one station.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// Distance along the axis from the beginning of the deck, m.
    pub station: f64,
    /// The deck's surface on the axis, ECEF, m. Where a barrier stands
    /// on the axis this is the roadway's surface carried under it.
    pub position: [f64; 3],
    /// Offsets of the deck's left and right edges, out to out, m.
    /// `None` on the ground.
    pub edges: Option<[f64; 2]>,
    /// How the deck's surface rises away from the axis, to the left and
    /// to the right, metres per metre: -0.02 is a 2% fall towards the
    /// edge. `None` on the ground.
    pub crossfall: Option<[f64; 2]>,
    /// The ground or water beside the deck. `None` where the lidar had
    /// none, or does not tell ground from anything else.
    pub beside: Option<Beside>,
    pub basis: Basis,
    /// For an interpolated section, a bound on the error of its height,
    /// m, as the module's notes say. Zero otherwise: a surveyed height
    /// is as good as the survey.
    pub uncertainty: f64,
}

/// A pier's footing as the lidar saw it from above: the returns under
/// the deck and above the water. Mostly the top of the pile cap and
/// some of the columns on it; the rest is in the deck's shadow.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pier {
    /// The middle of what was seen, along the axis, m.
    pub station: f64,
    /// The extent of what was seen along the axis, m: from, to.
    pub along: [f64; 2],
    /// The extent across it, offsets, m. The part under the deck's own
    /// middle is rarely seen, so this is a lower bound on the width.
    pub across: [f64; 2],
    /// The median height of the returns above the ellipsoid, m: about
    /// the top of the pile cap.
    pub height: f64,
    /// How many returns.
    pub returns: u32,
}

/// A pole on the deck: a lamp post or a sign, as the survey classified it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pole {
    pub station: f64,
    /// Offset of the middle of its returns, m. A lamp's arm reaches
    /// over the road, so the foot is further out than this.
    pub offset: f64,
    /// Its highest return above the ellipsoid, m.
    pub top: f64,
    /// Its highest return above the deck's surface on the axis, m.
    pub above_deck: f64,
    /// The offset of its shaft, m: the middle of the returns more than
    /// 1.5 m below its top. `None` where the shaft was not seen.
    pub foot: Option<f64>,
    /// The offset of the end of its arm, m: the return near its top
    /// that is furthest from the shaft. `None` without a `foot`.
    pub tip: Option<f64>,
}

/// A barrier or railing as one section of the survey saw it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BarrierPoint {
    pub station: f64,
    /// The middle of its returns, an offset, m.
    pub offset: f64,
    /// How far across the deck its returns reach, m. A lidar pulse is a
    /// few decimetres across where it lands, so this is the barrier's
    /// width at its foot and some of that besides.
    pub width: f64,
    /// Its top above the roadway under it, m: the height that 95 in a
    /// hundred of its returns are below.
    pub height: f64,
}

/// A barrier or a railing standing on the deck: a line of returns
/// above the roadway that runs on along the bridge. Vehicles are left
/// out, being wider and not in every section.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Barrier {
    /// By station, one for each section it was seen in: none where the
    /// survey has none, or a vehicle hid it.
    pub points: Vec<BarrierPoint>,
}

/// The stripes of a broken line.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dashes {
    /// From the beginning of one stripe to the beginning of the next, m.
    pub cycle: f64,
    /// The length of a stripe, m. A pulse's footprint lengthens it by
    /// a few decimetres.
    pub stripe: f64,
    /// The station at which a stripe begins, m; the others are whole
    /// cycles from it.
    pub phase: f64,
}

/// A line painted along the roadway.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marking {
    /// Its offset, m: the same all along the surveyed deck.
    pub offset: f64,
    /// How far its offset in each 500 m of deck strays from that, m,
    /// root mean square: a line that is not parallel to the axis shows
    /// here.
    pub spread: f64,
    /// How much stronger the returns from it are than from the roadway
    /// beside it: 0.05 is 5% stronger. A pulse is wider than a line, so
    /// this is a fraction of the paint's own.
    pub contrast: f64,
    /// For a broken line, its stripes. `None` for a solid one.
    pub dashes: Option<Dashes>,
}

/// A mapped way that runs over the bridge: a carriageway or a path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Way {
    /// Its id in OpenStreetMap.
    pub id: i64,
    /// Its `highway` tag: motorway, cycleway and so on.
    pub highway: String,
    /// Its `lanes` tag.
    pub lanes: Option<u32>,
    /// Which way traffic goes on a one-way way: 1 towards larger
    /// stations, -1 towards smaller, 0 both.
    pub direction: i8,
    /// The stations it covers, m: from, to.
    pub stations: [f64; 2],
    /// The mean offset of the mapped line from the axis, m. As good as
    /// the map: a few metres.
    pub offset: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OsmSource {
    /// When the OpenStreetMap file was cut.
    pub snapshot: String,
    /// The ways the bridge was measured along and the ways listed in
    /// `ways`, in the order given to the surveyor.
    pub ways: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LidarSource {
    /// The survey's name in the build.
    pub survey: String,
    /// The coordinate system its files name.
    pub crs: String,
    /// How many of its returns were within reach of the bridge.
    pub returns: u64,
}

/// What the description was made from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sources {
    pub osm: OsmSource,
    pub lidar: LidarSource,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bridge {
    pub format: u32,
    pub name: String,
    /// Notices that must go wherever this description, or anything made
    /// from it, is published. OpenStreetMap's is one.
    pub attribution: Vec<String>,
    pub sources: Sources,
    /// The station where the deck ends, m: the deck's length.
    pub length: f64,
    /// The spacing of `sections`, m.
    pub step: f64,
    /// By station, evenly `step` apart; one is at station 0.
    pub sections: Vec<Section>,
    /// The stretches of the deck no lidar had: from, to, m.
    pub unsurveyed: Vec<[f64; 2]>,
    /// By station.
    pub piers: Vec<Pier>,
    /// By station.
    pub poles: Vec<Pole>,
    /// By the offset of each one's first point.
    pub barriers: Vec<Barrier>,
    /// By offset.
    pub markings: Vec<Marking>,
    pub ways: Vec<Way>,
    /// The bridge's record in the National Bridge Inventory, for a
    /// bridge in the United States.
    pub inventory: Option<nbi::Record>,
}

/// The axes at a point of the axis.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// The deck's surface on the axis, ECEF, m.
    pub position: DVec3,
    /// Level, towards larger stations.
    pub along: DVec3,
    /// Level, to the right.
    pub right: DVec3,
    /// The ellipsoid's normal.
    pub up: DVec3,
}

/// The ellipsoid's outward normal at a latitude and longitude.
pub fn up(g: Geodetic) -> DVec3 {
    DVec3::new(g.lat.cos() * g.lon.cos(), g.lat.cos() * g.lon.sin(), g.lat.sin())
}

impl Section {
    pub fn position(&self) -> DVec3 {
        DVec3::from_array(self.position)
    }

    /// The deck's height above the ellipsoid on the axis, m.
    pub fn height(&self) -> f64 {
        geodesy::from_ecef(self.position()).height
    }

    /// The deck's width, out to out, m.
    pub fn width(&self) -> Option<f64> {
        self.edges.map(|[left, right]| right - left)
    }
}

impl Bridge {
    pub fn from_json(json: &str) -> Result<Bridge, String> {
        let bridge: Bridge = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if bridge.format != FORMAT {
            return Err(format!("bridge format {}, not {FORMAT}", bridge.format));
        }
        if bridge.sections.len() < 2 {
            return Err("a bridge needs two sections".into());
        }
        Ok(bridge)
    }

    /// The sections either side of a station and how far between them
    /// it is, from 0 to 1. Beyond the ends, the end pair, carried on.
    fn around(&self, station: f64) -> (&Section, &Section, f64) {
        let first = self.sections[0].station;
        let n = (((station - first) / self.step).floor().max(0.0) as usize).min(self.sections.len() - 2);
        let (a, b) = (&self.sections[n], &self.sections[n + 1]);
        (a, b, (station - a.station) / (b.station - a.station))
    }

    /// The axes at a station. The deck between two sections is straight.
    pub fn frame(&self, station: f64) -> Frame {
        let (a, b, t) = self.around(station);
        let position = a.position().lerp(b.position(), t);
        let up = up(geodesy::from_ecef(position));
        let chord = b.position() - a.position();
        let along = (chord - up * chord.dot(up)).normalize();
        Frame {
            position,
            along,
            right: along.cross(up),
            up,
        }
    }

    /// The deck's height above the ellipsoid on the axis at a station, m.
    pub fn height(&self, station: f64) -> f64 {
        geodesy::from_ecef(self.frame(station).position).height
    }

    /// The station and offset of a point, and its height above the
    /// ellipsoid: the inverse of `frame`. `None` for a point more than
    /// `reach` metres along the ground from the axis.
    pub fn locate(&self, point: DVec3, reach: f64) -> Option<(f64, f64, f64)> {
        let g = geodesy::from_ecef(point);
        let foot = geodesy::to_ecef(Geodetic { height: 0.0, ..g });
        // The nearest section on the ground, then the segments either
        // side of it.
        let feet: Vec<DVec3> = self
            .sections
            .iter()
            .map(|s| geodesy::to_ecef(Geodetic { height: 0.0, ..geodesy::from_ecef(s.position()) }))
            .collect();
        let nearest = (0..feet.len()).min_by(|&a, &b| {
            feet[a].distance_squared(foot).total_cmp(&feet[b].distance_squared(foot))
        })?;
        let up = up(g);
        (nearest.saturating_sub(1)..(nearest + 1).min(feet.len() - 1))
            .map(|n| {
                let chord = feet[n + 1] - feet[n];
                let along = (chord - up * chord.dot(up)).normalize();
                let t = ((foot - feet[n]).dot(along) / chord.dot(along)).clamp(
                    if n == 0 { f64::NEG_INFINITY } else { 0.0 },
                    if n + 2 == feet.len() { f64::INFINITY } else { 1.0 },
                );
                let off = foot - feet[n].lerp(feet[n + 1], t);
                let offset = off.dot(along.cross(up));
                let station = self.sections[n].station + t * (self.sections[n + 1].station - self.sections[n].station);
                (off.length(), station, offset)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .filter(|&(distance, ..)| distance <= reach)
            .map(|(_, station, offset)| (station, offset, g.height))
    }

    /// The sections of the deck itself, without the road before and after.
    pub fn deck(&self) -> impl Iterator<Item = &Section> {
        self.sections.iter().filter(|s| s.basis != Basis::Ground)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A level deck 20 m wide running north-east for 200 m at 37° N,
    /// 15 m above the ellipsoid, with 20 m of road either end.
    fn level() -> Bridge {
        let origin = Geodetic::from_degrees(37.0, -122.0, 0.0);
        let local = geodesy::local(geodesy::to_ecef(origin));
        let sections = (-2..=22)
            .map(|n| {
                let station = n as f64 * 10.0;
                let d = station / 2f64.sqrt();
                let g = local.offset(DVec3::new(d, d, 0.0));
                let on = (0.0..=200.0).contains(&station);
                Section {
                    station,
                    position: geodesy::to_ecef(Geodetic { height: 15.0, ..g }).to_array(),
                    edges: on.then_some([-10.0, 10.0]),
                    crossfall: on.then_some([-0.02, -0.02]),
                    beside: None,
                    basis: if on { Basis::Surveyed } else { Basis::Ground },
                    uncertainty: 0.0,
                }
            })
            .collect();
        Bridge {
            format: FORMAT,
            name: "Level".into(),
            attribution: Vec::new(),
            sources: Sources {
                osm: OsmSource { snapshot: String::new(), ways: Vec::new() },
                lidar: LidarSource { survey: String::new(), crs: String::new(), returns: 0 },
            },
            length: 200.0,
            step: 10.0,
            sections,
            unsurveyed: Vec::new(),
            piers: Vec::new(),
            poles: Vec::new(),
            barriers: Vec::new(),
            markings: Vec::new(),
            ways: Vec::new(),
            inventory: None,
        }
    }

    #[test]
    fn the_file_round_trips() {
        let bridge = level();
        let back = Bridge::from_json(&serde_json::to_string(&bridge).unwrap()).unwrap();
        assert_eq!(back, bridge);
        let other = serde_json::to_string(&Bridge { format: FORMAT + 1, ..bridge }).unwrap();
        assert!(Bridge::from_json(&other).is_err());
    }

    #[test]
    fn a_point_is_found_where_the_frame_puts_it() {
        let bridge = level();
        for (station, offset, above) in [(0.0, 0.0, 0.0), (37.0, 8.5, 2.0), (163.0, -9.0, -4.0), (-15.0, 3.0, 0.0), (215.0, -2.0, 1.0)] {
            let frame = bridge.frame(station);
            let point = frame.position + frame.right * offset + frame.up * above;
            let (s, o, h) = bridge.locate(point, 50.0).unwrap();
            assert!((s - station).abs() < 1e-3, "station {s}, not {station}");
            assert!((o - offset).abs() < 1e-3, "offset {o}, not {offset}");
            assert!((h - 15.0 - above).abs() < 1e-3, "height {h}");
        }
        let frame = bridge.frame(100.0);
        assert!(bridge.locate(frame.position + frame.right * 80.0, 50.0).is_none());
    }

    #[test]
    fn right_is_south_east_of_a_deck_running_north_east() {
        let bridge = level();
        let frame = bridge.frame(100.0);
        let ned = geodesy::local(frame.position).frame.conjugate();
        let (along, right) = (ned * frame.along, ned * frame.right);
        assert!((along.x - along.y).abs() < 1e-3 && along.x > 0.7 && along.z.abs() < 1e-9, "{along}");
        assert!(right.x < -0.7 && right.y > 0.7 && right.z.abs() < 1e-9, "{right}");
        assert_eq!(bridge.deck().count(), 21);
        assert!((bridge.height(55.0) - 15.0).abs() < 1e-3);
    }
}
