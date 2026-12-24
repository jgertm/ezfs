//! Where flights start: an airport's runways, as the build has them
//! from the aviation authority's record.
//!
//! # The file
//!
//! `<name>.runways.json`, written by `modeller airport` from the
//! airport as measured (`landmark::airport`) and fetched by the page.
//! JSON, an `Airport`:
//!
//! ```json
//! {
//!   "name": "PALO ALTO",
//!   "ident": "PAO",
//!   "runways": [{
//!     "width": 21.336,
//!     "ends": [{"id": "13", "lat": 37.4637, "lon": -122.1176, "displaced": 0.0},
//!              {"id": "31", "lat": 37.4585, "lon": -122.1124, "displaced": 0.0}]
//!   }]
//! }
//! ```
//!
//! Latitudes and longitudes are degrees in WGS 84 (ITRF2014 at epoch
//! 2010.0): the build has taken them there from the record's datum.
//! `width` and `displaced`, how far the landing threshold is from the
//! end, are metres. There is no height: an aircraft stands on the
//! terrain, and so does the runway that is drawn (`landmark::pavement`).
//! The file holds nothing from OpenStreetMap.
//!
//! The same record, of any airport the build knows, comes from the
//! index of airports (`crate::index`), which the page fetches when a
//! flight is to start elsewhere than Palo Alto.

use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};
use geodesy::{self, Geodetic};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct End {
    /// The end's designator: `31`.
    pub id: String,
    pub lat: f64,
    pub lon: f64,
    pub displaced: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Runway {
    pub width: f64,
    pub ends: [End; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Airport {
    pub name: String,
    pub ident: String,
    pub runways: Vec<Runway>,
}

/// A runway laid out on the earth, to take off along.
#[derive(Clone, Copy, Debug)]
pub struct Site {
    /// Runway centre on the ellipsoid, ECEF.
    pub centre: DVec3,
    /// Rotates NED vectors at the runway centre into ECEF.
    pub frame: DQuat,
    /// True heading of the runway, rad.
    pub heading: f64,
    pub length: f64,
    pub width: f64,
    /// How far the landing threshold of the end taken off from is from
    /// that end, m: the length of its displaced threshold, or nothing.
    /// For landing (and its paint): a take-off may use the pavement
    /// before it, and starts at the end.
    pub displaced: f64,
}

impl Site {
    /// Whether a place is on the runway, whatever its height.
    pub fn holds(&self, at: Geodetic) -> bool {
        let from = self.frame.conjugate() * (geodesy::to_ecef(Geodetic { height: 0.0, ..at }) - self.centre);
        let (sin, cos) = self.heading.sin_cos();
        (from.x * cos + from.y * sin).abs() <= self.length / 2.0 && (from.y * cos - from.x * sin).abs() <= self.width / 2.0
    }
}

/// How far down the runway from its end a flight starts, m: the whole
/// aircraft on the pavement, its tail clear of the end.
pub const DOWN_THE_RUNWAY: f64 = 30.0;

/// How much less headwind than the most an end may have, m/s, and still
/// be taken for the longer runway: half a knot, so that parallel
/// runways, and every runway in a calm, are told apart by length.
const HEADWIND_TIE: f64 = 0.25;

/// How much longer a runway must be than another to be the longer, m:
/// half a foot, less than the record gives lengths to, so that two
/// runways published as long as each other are, and the first is taken.
const LENGTH_TIE: f64 = 0.15;

impl Airport {
    pub fn from_json(json: &str) -> Result<Airport, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }

    /// The runway whose end is `id`, to take off from that end; or,
    /// without one of that name, the first runway from its first end.
    pub fn site(&self, id: &str) -> Option<Site> {
        self.takeoff(id).or_else(|| self.runways.first().map(|runway| Self::laid_out(runway, 0)))
    }

    /// The runway whose end is `id`, to take off from that end, if the
    /// airport has an end of that name.
    pub fn takeoff(&self, id: &str) -> Option<Site> {
        self.runways
            .iter()
            .find_map(|runway| runway.ends.iter().position(|end| end.id == id).map(|n| Self::laid_out(runway, n)))
    }

    /// Every end to take off from, in the record's order, with the
    /// runway laid out from it.
    pub fn takeoffs(&self) -> Vec<(&End, Site)> {
        self.runways.iter().flat_map(|runway| (0..2).map(move |n| (&runway.ends[n], Self::laid_out(runway, n)))).collect()
    }

    /// The end to take off from in `wind`, the air's velocity north,
    /// east and down, m/s: the one with the most headwind, and of those
    /// within half a knot of it, the longest runway's, and of runways as
    /// long, the first; in a calm, the longest runway's first end. None
    /// for an airport without runways.
    pub fn into_wind(&self, wind: DVec3) -> Option<&End> {
        let takeoffs = self.takeoffs();
        let headwind = |site: &Site| -(wind.x * site.heading.cos() + wind.y * site.heading.sin());
        let most = takeoffs.iter().map(|(_, site)| headwind(site)).fold(f64::NEG_INFINITY, f64::max);
        let mut best: Option<&(&End, Site)> = None;
        for takeoff in takeoffs.iter().filter(|(_, site)| headwind(site) >= most - HEADWIND_TIE) {
            if best.is_none_or(|(_, b)| takeoff.1.length > b.length + LENGTH_TIE) {
                best = Some(takeoff);
            }
        }
        best.map(|(end, _)| *end)
    }

    /// The runway laid out to take off from its end `n`.
    fn laid_out(runway: &Runway, n: usize) -> Site {
        let [start, end] = [&runway.ends[n], &runway.ends[1 - n]].map(|e| geodesy::to_ecef(Geodetic::from_degrees(e.lat, e.lon, 0.0)));
        let local = geodesy::local((start + end) / 2.0);
        let along = local.frame.conjugate() * (end - start);
        Site {
            centre: geodesy::to_ecef(Geodetic { height: 0.0, ..local.geodetic }),
            frame: local.frame,
            heading: along.y.atan2(along.x),
            length: along.truncate().length(),
            width: runway.width,
            displaced: runway.ends[n].displaced,
        }
    }
}

impl Site {
    /// Where a flight starts: on the centreline, `DOWN_THE_RUNWAY` from
    /// the end taken off from. Not from a displaced threshold, which is
    /// displaced for landing: a take-off may use the pavement before it.
    pub fn start(&self) -> Geodetic {
        self.on_centreline(DOWN_THE_RUNWAY - self.length / 2.0)
    }

    /// Latitude and longitude of the point `along` metres down the runway
    /// from its centre, on the ellipsoid.
    pub fn on_centreline(&self, along: f64) -> Geodetic {
        let (sin, cos) = self.heading.sin_cos();
        let level = geodesy::from_ecef(self.centre + self.frame * DVec3::new(cos, sin, 0.0) * along);
        Geodetic {
            height: 0.0,
            ..level
        }
    }
}
