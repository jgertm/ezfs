//! From celestial axes to the earth's.
//!
//! Three steps take a direction in the mean equator and equinox of
//! J2000.0 (where star catalogues give it, and which the ICRS matches to
//! within 0.02 arcseconds) to the earth-fixed axes the simulation uses:
//!
//! 1. Precession to the mean equator and equinox of date: the IAU 1976
//!    angles ζ, z, θ of Lieske et al. (1977), as Meeus, "Astronomical
//!    Algorithms", 2nd ed. (1998), equations 21.3, gives them.
//! 2. Nutation to the true equator and equinox of date: the largest four
//!    terms of the IAU 1980 series, Meeus chapter 22, good to 0.5" in
//!    longitude and 0.1" in obliquity.
//! 3. The earth's rotation by the Greenwich apparent sidereal time:
//!    mean sidereal time by the IAU 1982 expression (Meeus 12.4) plus the
//!    equation of the equinoxes.
//!
//! Left out: polar motion (under 0.5"), and UT1 - UTC (under 0.9 s of
//! rotation, 14"). Arcseconds are well below a pixel.

use std::f64::consts::TAU;

use glam::{DMat3, DVec3};

use crate::time;

/// An arcsecond, rad.
pub const ARCSECOND: f64 = std::f64::consts::PI / (180.0 * 3600.0);

/// A rotation of the coordinate axes about x by `angle`: the R1 of the
/// IERS Conventions (2010), section 5.1. A vector's components in the
/// turned axes are the matrix times its components in the old ones.
pub fn r1(angle: f64) -> DMat3 {
    let (s, c) = angle.sin_cos();
    DMat3::from_cols(DVec3::new(1.0, 0.0, 0.0), DVec3::new(0.0, c, -s), DVec3::new(0.0, s, c))
}

/// About y: R2.
pub fn r2(angle: f64) -> DMat3 {
    let (s, c) = angle.sin_cos();
    DMat3::from_cols(DVec3::new(c, 0.0, s), DVec3::new(0.0, 1.0, 0.0), DVec3::new(-s, 0.0, c))
}

/// About z: R3.
pub fn r3(angle: f64) -> DMat3 {
    let (s, c) = angle.sin_cos();
    DMat3::from_cols(DVec3::new(c, -s, 0.0), DVec3::new(s, c, 0.0), DVec3::new(0.0, 0.0, 1.0))
}

/// The unit vector of a longitude and latitude, rad, in the axes they
/// are measured in.
pub fn unit(longitude: f64, latitude: f64) -> DVec3 {
    let (sin_lat, cos_lat) = latitude.sin_cos();
    let (sin_lon, cos_lon) = longitude.sin_cos();
    DVec3::new(cos_lat * cos_lon, cos_lat * sin_lon, sin_lat)
}

/// The mean obliquity of the ecliptic, rad, at `t` Julian centuries of
/// TT from J2000.0: Meeus 22.2, from Lieske et al. (1977).
pub fn mean_obliquity(t: f64) -> f64 {
    (84_381.448 - 46.8150 * t - 0.00059 * t * t + 0.001813 * t * t * t) * ARCSECOND
}

/// Nutation in longitude and in obliquity, rad: Meeus chapter 22, the
/// four largest terms.
pub fn nutation(t: f64) -> (f64, f64) {
    let omega = (125.04452 - 1934.136261 * t).to_radians();
    let sun = (280.4665 + 36_000.7698 * t).to_radians();
    let moon = (218.3165 + 481_267.8813 * t).to_radians();
    let longitude = -17.20 * omega.sin() - 1.32 * (2.0 * sun).sin() - 0.23 * (2.0 * moon).sin()
        + 0.21 * (2.0 * omega).sin();
    let obliquity =
        9.20 * omega.cos() + 0.57 * (2.0 * sun).cos() + 0.10 * (2.0 * moon).cos() - 0.09 * (2.0 * omega).cos();
    (longitude * ARCSECOND, obliquity * ARCSECOND)
}

/// Precession from the mean equator and equinox of J2000.0 to those of
/// date: Meeus 21.3.
pub fn precession(t: f64) -> DMat3 {
    let zeta = (2306.2181 * t + 0.30188 * t * t + 0.017998 * t * t * t) * ARCSECOND;
    let z = (2306.2181 * t + 1.09468 * t * t + 0.018203 * t * t * t) * ARCSECOND;
    let theta = (2004.3109 * t - 0.42665 * t * t - 0.041833 * t * t * t) * ARCSECOND;
    r3(-z) * r2(theta) * r3(-zeta)
}

/// Greenwich mean sidereal time, rad, at a Julian date in UT1: Meeus
/// 12.4.
pub fn mean_sidereal_time(jd_ut1: f64) -> f64 {
    let d = jd_ut1 - time::J2000;
    let t = d / time::CENTURY;
    let degrees = 280.460_618_37 + 360.985_647_366_29 * d + 0.000_387_933 * t * t - t * t * t / 38_710_000.0;
    degrees.to_radians().rem_euclid(TAU)
}

/// How the sky stands over the earth at an instant.
#[derive(Clone, Copy, Debug)]
pub struct Orientation {
    /// Julian centuries of TT since J2000.0.
    pub t: f64,
    /// Nutation in longitude, rad.
    pub nutation_longitude: f64,
    /// The true obliquity of the ecliptic, rad.
    pub obliquity: f64,
    /// Greenwich apparent sidereal time, rad.
    pub sidereal_time: f64,
}

impl Orientation {
    pub fn at(utc: f64) -> Orientation {
        let t = time::centuries_tt(utc);
        let (nutation_longitude, nutation_obliquity) = nutation(t);
        let obliquity = mean_obliquity(t) + nutation_obliquity;
        let sidereal_time = mean_sidereal_time(time::jd_ut1(utc)) + nutation_longitude * obliquity.cos();
        Orientation {
            t,
            nutation_longitude,
            obliquity,
            sidereal_time,
        }
    }

    /// From the true equator and equinox of date to ECEF.
    pub fn equator_to_ecef(&self) -> DMat3 {
        r3(self.sidereal_time)
    }

    /// From the true ecliptic and equinox of date (a longitude that
    /// includes the nutation) to ECEF.
    pub fn ecliptic_to_ecef(&self) -> DMat3 {
        self.equator_to_ecef() * r1(-self.obliquity)
    }

    /// From the mean equator and equinox of J2000.0 to ECEF.
    pub fn j2000_to_ecef(&self) -> DMat3 {
        let mean_obliquity = mean_obliquity(self.t);
        let nutation = r1(-self.obliquity) * r3(-self.nutation_longitude) * r1(mean_obliquity);
        self.equator_to_ecef() * nutation * precession(self.t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Meeus example 12.a: 1987-04-10 0h UT, mean sidereal time
    /// 13h10m46.3668s; example 12.b at 19h21m00s UT, 8h34m57.0896s.
    #[test]
    fn sidereal_time_is_meeus_s() {
        let hms = |h: f64, m: f64, s: f64| (h + m / 60.0 + s / 3600.0) * 15f64.to_radians();
        let a = mean_sidereal_time(2_446_895.5);
        assert!((a - hms(13.0, 10.0, 46.3668)).abs() < 1e-8, "{a}");
        let b = mean_sidereal_time(2_446_896.30625);
        assert!((b - hms(8.0, 34.0, 57.0896)).abs() < 1e-8, "{b}");
    }

    /// Meeus example 21.b: θ Persei from J2000.0 to 2028 November 13.19
    /// TD, with its proper motion already applied, goes from
    /// α 41.054063°, δ 49.227750° to α 41.547214°, δ 49.348483°.
    #[test]
    fn precession_is_meeus_s() {
        let t = (2_462_088.69 - time::J2000) / time::CENTURY;
        let v = precession(t) * unit(41.054063f64.to_radians(), 49.227750f64.to_radians());
        let ra = v.y.atan2(v.x).to_degrees();
        let dec = v.z.asin().to_degrees();
        assert!((ra - 41.547214).abs() < 2e-6, "{ra}");
        assert!((dec - 49.348483).abs() < 2e-6, "{dec}");
    }

    /// Meeus example 22.a, 1987-04-10 0h TD: Δψ = -3.788", Δε = 9.443",
    /// ε = 23°26'36.850". The four terms come within half an arcsecond.
    #[test]
    fn nutation_is_close_to_meeus_s() {
        let t = (2_446_895.5 - time::J2000) / time::CENTURY;
        let (dpsi, deps) = nutation(t);
        assert!((dpsi / ARCSECOND + 3.788).abs() < 0.5, "{}", dpsi / ARCSECOND);
        assert!((deps / ARCSECOND - 9.443).abs() < 0.1, "{}", deps / ARCSECOND);
        let eps = (mean_obliquity(t) + deps) / ARCSECOND;
        assert!((eps - (23.0 * 3600.0 + 26.0 * 60.0 + 36.850)).abs() < 0.1, "{eps}");
    }

    #[test]
    fn rotations_turn_the_axes() {
        // Turning the axes a quarter turn about z puts the old y axis
        // along the new x.
        let v = r3(std::f64::consts::FRAC_PI_2) * DVec3::Y;
        assert!((v - DVec3::X).length() < 1e-12);
    }
}
