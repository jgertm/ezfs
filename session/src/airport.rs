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

use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};
use sim::geodesy::{self, Geodetic};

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
}

impl Airport {
    pub fn from_json(json: &str) -> Result<Airport, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }

    /// The runway whose end is `id`, to take off from that end; or,
    /// without one of that name, the first runway from its first end.
    pub fn site(&self, id: &str) -> Option<Site> {
        let from = |runway: &Runway, n: usize| {
            let [start, end] = [&runway.ends[n], &runway.ends[1 - n]].map(|e| geodesy::to_ecef(Geodetic::from_degrees(e.lat, e.lon, 0.0)));
            let local = geodesy::local((start + end) / 2.0);
            let along = local.frame.conjugate() * (end - start);
            Site {
                centre: geodesy::to_ecef(Geodetic { height: 0.0, ..local.geodetic }),
                frame: local.frame,
                heading: along.y.atan2(along.x),
                length: along.truncate().length(),
                width: runway.width,
            }
        };
        self.runways
            .iter()
            .find_map(|runway| runway.ends.iter().position(|end| end.id == id).map(|n| from(runway, n)))
            .or_else(|| self.runways.first().map(|runway| from(runway, 0)))
    }
}

impl Site {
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
