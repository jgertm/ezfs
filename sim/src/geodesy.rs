//! The shape of the earth: the WGS84 ellipsoid, and conversions between
//! earth-centred coordinates and latitude, longitude and height.
//!
//! ECEF is the earth-centred, earth-fixed frame: x through the equator at
//! the prime meridian, z through the north pole. Angles are radians and
//! lengths metres. Height is measured above the ellipsoid, which the
//! simulation treats as mean sea level.

use glam::{DMat3, DQuat, DVec3};
use serde::{Deserialize, Serialize};

/// Equatorial radius, m.
pub const A: f64 = 6_378_137.0;
/// Flattening.
pub const F: f64 = 1.0 / 298.257_223_563;
/// First eccentricity squared.
pub const E2: f64 = F * (2.0 - F);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Geodetic {
    pub lat: f64,
    pub lon: f64,
    pub height: f64,
}

impl Geodetic {
    pub fn from_degrees(lat: f64, lon: f64, height: f64) -> Geodetic {
        Geodetic {
            lat: lat.to_radians(),
            lon: lon.to_radians(),
            height,
        }
    }
}

/// Radius of curvature east-west (in the prime vertical), m.
pub fn normal_radius(lat: f64) -> f64 {
    A / (1.0 - E2 * lat.sin().powi(2)).sqrt()
}

/// Radius of curvature north-south (along the meridian), m.
pub fn meridian_radius(lat: f64) -> f64 {
    A * (1.0 - E2) / (1.0 - E2 * lat.sin().powi(2)).powf(1.5)
}

pub fn to_ecef(g: Geodetic) -> DVec3 {
    let (sin_lat, cos_lat) = g.lat.sin_cos();
    let (sin_lon, cos_lon) = g.lon.sin_cos();
    let n = normal_radius(g.lat);
    DVec3::new(
        (n + g.height) * cos_lat * cos_lon,
        (n + g.height) * cos_lat * sin_lon,
        (n * (1.0 - E2) + g.height) * sin_lat,
    )
}

pub fn from_ecef(p: DVec3) -> Geodetic {
    let r = p.x.hypot(p.y);
    // Fixed-point iteration on the latitude; each round shrinks the error
    // by a factor of about e^2, so a few are enough for sub-millimetre
    // accuracy anywhere near the surface.
    let lat = (0..6).fold(p.z.atan2(r * (1.0 - E2)), |lat, _| {
        (p.z + E2 * normal_radius(lat) * lat.sin()).atan2(r)
    });
    let (sin_lat, cos_lat) = lat.sin_cos();
    let n = normal_radius(lat);
    Geodetic {
        lat,
        lon: p.y.atan2(p.x),
        // Either form works away from the pole or the equator; use
        // whichever is well conditioned.
        height: if cos_lat.abs() > sin_lat.abs() {
            r / cos_lat - n
        } else {
            p.z / sin_lat - n * (1.0 - E2)
        },
    }
}

/// Rotation from the local NED frame (north, east, down) at a point on
/// the earth into ECEF.
pub fn ned_frame(lat: f64, lon: f64) -> DQuat {
    let (sin_lat, cos_lat) = lat.sin_cos();
    let (sin_lon, cos_lon) = lon.sin_cos();
    DQuat::from_mat3(&DMat3::from_cols(
        DVec3::new(-sin_lat * cos_lon, -sin_lat * sin_lon, cos_lat),
        DVec3::new(-sin_lon, cos_lon, 0.0),
        DVec3::new(-cos_lat * cos_lon, -cos_lat * sin_lon, -sin_lat),
    ))
}

/// Where a point is on the earth, and which way is north, east and down
/// there.
#[derive(Clone, Copy, Debug)]
pub struct Local {
    pub geodetic: Geodetic,
    /// Rotates local NED vectors into ECEF.
    pub frame: DQuat,
}

pub fn local(pos: DVec3) -> Local {
    let geodetic = from_ecef(pos);
    Local {
        geodetic,
        frame: ned_frame(geodetic.lat, geodetic.lon),
    }
}

impl Local {
    /// The geodetic position of a point a short NED offset away. Ignores
    /// the earth's curvature over the offset, so only for nearby points.
    pub fn offset(&self, ned: DVec3) -> Geodetic {
        let g = self.geodetic;
        Geodetic {
            lat: g.lat + ned.x / (meridian_radius(g.lat) + g.height),
            lon: g.lon + ned.y / ((normal_radius(g.lat) + g.height) * g.lat.cos()),
            height: g.height - ned.z,
        }
    }
}

/// Ground height above the ellipsoid at a latitude and longitude, m.
pub type Terrain<'a> = &'a dyn Fn(f64, f64) -> f64;

/// A world with no terrain: the bare ellipsoid.
pub fn sea_level(_lat: f64, _lon: f64) -> f64 {
    0.0
}
