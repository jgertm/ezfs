//! Coordinate frames and the shape of the Earth.
//!
//! Positions use ITRF2014 at epoch 2010.0. WGS 84 (G2139) agrees within centimetres. This crate calls the frame WGS 84.
//! The Earth-centred, Earth-fixed (ECEF) x-axis passes through the equator at the prime meridian. Its z-axis passes through the North Pole.
//! Geodetic coordinates specify latitude, longitude, and height above the WGS 84 ellipsoid. Default units are radians and metres.
//!
//! Sea level follows the geoid. Its height relative to the ellipsoid can reach approximately 100 metres in either direction. See `sim::Earth`.

mod frames;
pub mod gravity;
mod projection;

use glam::{DMat3, DQuat, DVec3};
use serde::{Deserialize, Serialize};

pub use frames::{nad83_to_wgs84, wgs84_to_nad83};
pub use projection::TransverseMercator;

/// An ellipsoid of revolution approximating the earth.
#[derive(Clone, Copy, Debug)]
pub struct Ellipsoid {
    /// Equatorial radius, m.
    pub a: f64,
    /// Flattening.
    pub f: f64,
}

/// The WGS 84 ellipsoid, which positions in this simulation refer to.
pub const WGS84: Ellipsoid = Ellipsoid {
    a: 6_378_137.0,
    f: 1.0 / 298.257_223_563,
};

/// The GRS 80 ellipsoid, which NAD 83 refers to. A tenth of a millimetre
/// flatter than WGS 84 at the poles.
pub const GRS80: Ellipsoid = Ellipsoid {
    a: 6_378_137.0,
    f: 1.0 / 298.257_222_101,
};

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

impl Ellipsoid {
    /// First eccentricity squared.
    pub fn e2(&self) -> f64 {
        self.f * (2.0 - self.f)
    }

    /// Radius of curvature east-west (in the prime vertical), m.
    pub fn normal_radius(&self, lat: f64) -> f64 {
        self.a / (1.0 - self.e2() * lat.sin().powi(2)).sqrt()
    }

    /// Radius of curvature north-south (along the meridian), m.
    pub fn meridian_radius(&self, lat: f64) -> f64 {
        self.a * (1.0 - self.e2()) / (1.0 - self.e2() * lat.sin().powi(2)).powf(1.5)
    }

    pub fn to_ecef(&self, g: Geodetic) -> DVec3 {
        self.on_graticule(g.lat.sin_cos(), self.normal_radius(g.lat), g.lon.sin_cos(), g.height)
    }

    /// `to_ecef`, for the points of a grid of parallels and meridians:
    /// with the sine and cosine of the latitude and its
    /// `normal_radius`, which are a parallel's, and the sine and cosine
    /// of the longitude, which are a meridian's, each worked out once.
    pub fn on_graticule(&self, (sin_lat, cos_lat): (f64, f64), n: f64, (sin_lon, cos_lon): (f64, f64), height: f64) -> DVec3 {
        DVec3::new(
            (n + height) * cos_lat * cos_lon,
            (n + height) * cos_lat * sin_lon,
            (n * (1.0 - self.e2()) + height) * sin_lat,
        )
    }

    pub fn from_ecef(&self, p: DVec3) -> Geodetic {
        let e2 = self.e2();
        let r = p.x.hypot(p.y);
        // Fixed-point iteration on the latitude; each round shrinks the
        // error by a factor of about e^2, so a few are enough for
        // sub-millimetre accuracy anywhere near the surface.
        let mut lat = p.z.atan2(r * (1.0 - e2));
        for _ in 0..6 {
            let next = (p.z + e2 * self.normal_radius(lat) * lat.sin()).atan2(r);
            // Once the iterate is bit-identical, every remaining round
            // repeats it. Keep the six-round limit and exact result,
            // including signed zero, without solving a fixed point again.
            if next.to_bits() == lat.to_bits() { break; }
            lat = next;
        }
        let (sin_lat, cos_lat) = lat.sin_cos();
        let n = self.normal_radius(lat);
        Geodetic {
            lat,
            lon: p.y.atan2(p.x),
            // Either form works away from the pole or the equator; use
            // whichever is well conditioned.
            height: if cos_lat.abs() > sin_lat.abs() {
                r / cos_lat - n
            } else {
                p.z / sin_lat - n * (1.0 - e2)
            },
        }
    }
}

/// Radius of curvature east-west on the WGS 84 ellipsoid, m.
pub fn normal_radius(lat: f64) -> f64 {
    WGS84.normal_radius(lat)
}

/// Radius of curvature north-south on the WGS 84 ellipsoid, m.
pub fn meridian_radius(lat: f64) -> f64 {
    WGS84.meridian_radius(lat)
}

pub fn to_ecef(g: Geodetic) -> DVec3 {
    WGS84.to_ecef(g)
}

pub fn from_ecef(p: DVec3) -> Geodetic {
    WGS84.from_ecef(p)
}

/// The latitude and longitude of a point within a few kilometres of the
/// ellipsoid, rad: those of `from_ecef` to 3 nanometres on the ground,
/// without its rounds. It is one step of B. R. Bowring, "Transformation
/// from spatial to geographical coordinates", Survey Review 23 (181),
/// 323-327, 1976, which is exact on the ellipsoid.
pub fn near_ellipsoid(p: DVec3) -> (f64, f64) {
    let Ellipsoid { a, f } = WGS84;
    let e2 = WGS84.e2();
    let r = (p.x * p.x + p.y * p.y).sqrt();
    // The reduced latitude of the point below, by its sine and cosine.
    let across = r * (1.0 - f);
    let long = (p.z * p.z + across * across).sqrt();
    let (sin, cos) = (p.z / long, across / long);
    let up = p.z + e2 / (1.0 - e2) * a * (1.0 - f) * sin * sin * sin;
    (up.atan2(r - e2 * a * cos * cos * cos), p.y.atan2(p.x))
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

#[cfg(test)]
mod tests {
    use super::*;

    // Use six iterations for the reference result.
    fn fixed_six(ellipsoid: &Ellipsoid, p: DVec3) -> Geodetic {
        let e2 = ellipsoid.e2();
        let r = p.x.hypot(p.y);
        // Fixed-point iteration on the latitude; each round shrinks the
        // error by a factor of about e^2, so a few are enough for
        // sub-millimetre accuracy anywhere near the surface.
        let lat = (0..6).fold(p.z.atan2(r * (1.0 - e2)), |lat, _| {
            (p.z + e2 * ellipsoid.normal_radius(lat) * lat.sin()).atan2(r)
        });
        let (sin_lat, cos_lat) = lat.sin_cos();
        let n = ellipsoid.normal_radius(lat);
        Geodetic {
            lat,
            lon: p.y.atan2(p.x),
            // Either form works away from the pole or the equator; use
            // whichever is well conditioned.
            height: if cos_lat.abs() > sin_lat.abs() {
                r / cos_lat - n
            } else {
                p.z / sin_lat - n * (1.0 - e2)
            },
        }
    }

    #[test]
    fn converged_coordinates_match_all_six_rounds_bit_for_bit() {
        for lat in (-90..=90).step_by(5) {
            for lon in (-180..=180).step_by(5) {
                for height in [-1_000_000.0, -100.0, 0.0, 100.0, 20_000.0, 1_000_000.0, 100_000_000.0] {
                    let p = to_ecef(Geodetic::from_degrees(lat as f64, lon as f64, height));
                    let expected = fixed_six(&WGS84, p);
                    let got = from_ecef(p);
                    assert_eq!([got.lat, got.lon, got.height].map(f64::to_bits),
                               [expected.lat, expected.lon, expected.height].map(f64::to_bits),
                               "{lat},{lon},{height}");
                }
            }
        }
        for x in [-0.0, 0.0, 1.0] {
            for y in [-0.0, 0.0, 1.0] {
                for z in [-0.0, 0.0, 1.0] {
                    let p = DVec3::new(x, y, z);
                    let expected = fixed_six(&WGS84, p);
                    let got = from_ecef(p);
                    assert_eq!([got.lat, got.lon, got.height].map(f64::to_bits),
                               [expected.lat, expected.lon, expected.height].map(f64::to_bits));
                }
            }
        }
    }

    #[test]
    fn a_point_near_the_ellipsoid_is_where_the_rounds_put_it() {
        for lat in -90..=90 {
            for lon in (-180..=180).step_by(15) {
                for (height, within) in [(-300.0, 3e-9), (0.0, 3e-9), (300.0, 3e-9), (9_000.0, 1e-6)] {
                    let p = to_ecef(Geodetic::from_degrees(0.997 * f64::from(lat), f64::from(lon), height));
                    let (want, got) = (from_ecef(p), near_ellipsoid(p));
                    // On the ground, m.
                    let off = [got.0 - want.lat, got.1 - want.lon].map(|rad| rad.abs() * WGS84.a);
                    assert!(off[0] < within && off[1] == 0.0, "{lat}, {lon}, {height}: {off:?} m");
                }
            }
        }
    }

    #[test]
    fn geodetic_coordinates_round_trip() {
        for (lat, lon, height) in [
            (37.4585, -122.1120, 2.0),
            (-33.9461, 151.1772, 12_000.0),
            (0.0, 0.0, -50.0),
            (89.9, 45.0, 300.0),
            (-90.0, 0.0, 0.0),
        ] {
            let g = Geodetic::from_degrees(lat, lon, height);
            let back = from_ecef(to_ecef(g));
            assert!((back.lat - g.lat).abs() < 1e-11, "{lat} {lon}: lat {}", back.lat);
            assert!((back.height - g.height).abs() < 1e-4, "{lat} {lon}: height {}", back.height);
            if lat.abs() < 90.0 {
                assert!((back.lon - g.lon).abs() < 1e-11, "{lat} {lon}: lon {}", back.lon);
            }
        }
    }

    #[test]
    fn a_minute_of_latitude_is_a_nautical_mile() {
        let south = Geodetic::from_degrees(37.0, -122.0, 0.0);
        let north = Geodetic::from_degrees(37.0 + 1.0 / 60.0, -122.0, 0.0);
        let distance = to_ecef(north).distance(to_ecef(south));
        assert!((distance - 1852.0).abs() < 5.0, "{distance} m");

        // The local frame agrees: the step is north, level, and nothing else.
        let ned = local(to_ecef(south)).frame.conjugate() * (to_ecef(north) - to_ecef(south));
        assert!((ned.x - distance).abs() < 0.01 && ned.y.abs() < 1e-6, "{ned}");
    }
}
