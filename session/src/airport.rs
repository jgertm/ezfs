//! Where flights start. Airports will come from map data eventually; for
//! now there is one, with a single runway described by its two ends.

use glam::{DQuat, DVec3};
use sim::geodesy::{self, Geodetic};

#[derive(Clone, Copy, Debug)]
pub struct Airport {
    /// Runway ends as (latitude, longitude) in degrees. Flights take off
    /// from the first toward the second.
    pub runway: [(f64, f64); 2],
    /// Runway width, m.
    pub width: f64,
}

/// Palo Alto, runway 31. End coordinates from OurAirports.
pub const KPAO: Airport = Airport {
    runway: [(37.458_499_91, -122.111_999_5), (37.463_798_52, -122.117_996_2)],
    width: 21.0,
};

/// An airport's runway laid out on the earth.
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

pub fn site(airport: &Airport) -> Site {
    let [start, end] = airport
        .runway
        .map(|(lat, lon)| geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.0)));
    let local = geodesy::local((start + end) / 2.0);
    let along = local.frame.conjugate() * (end - start);
    Site {
        centre: geodesy::to_ecef(Geodetic {
            height: 0.0,
            ..local.geodetic
        }),
        frame: local.frame,
        heading: along.y.atan2(along.x),
        length: along.truncate().length(),
        width: airport.width,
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
