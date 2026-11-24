//! Gravity of the WGS 84 level ellipsoid ("normal gravity"), anywhere on
//! or above it, and the earth's rotation.
//!
//! Normal gravity is the gravity of an ellipsoid of revolution that has
//! the earth's mass and rotation rate and whose surface is an
//! equipotential. It has a closed form in ellipsoidal-harmonic
//! coordinates, exact at every height, which is what this module
//! evaluates. It includes the centrifugal acceleration of the rotating
//! earth, so it is what a plumb line and a scale measure, and it is not
//! along the geodetic vertical away from the surface.
//!
//! Source: NIMA Technical Report TR8350.2, "Department of Defense World
//! Geodetic System 1984", third edition, amendment 1 (2000): the defining
//! parameters of table 3.1, the closed formulas of section 4.2 (equations
//! 4-5 to 4-16), which are those of Heiskanen and Moritz, "Physical
//! Geodesy" (1967), section 2-8.
//!
//! What it leaves out is the real earth's departure from that ellipsoid:
//! gravity anomalies, up to a few parts in ten thousand, and the
//! deflection of the vertical, up to a minute of arc in mountains.

use glam::DVec3;

use crate::WGS84;

/// The earth's gravitational constant times its mass, atmosphere
/// included, m^3/s^2. TR8350.2 table 3.1.
pub const GM: f64 = 3.986_004_418e14;

/// The earth's rotation rate, rad/s. TR8350.2 table 3.1.
pub const ROTATION_RATE: f64 = 7.292_115e-5;

/// The earth's angular velocity in ECEF axes, rad/s.
pub const ROTATION: DVec3 = DVec3::new(0.0, 0.0, ROTATION_RATE);

/// Gravity at an ECEF position, m/s^2, in ECEF axes: gravitation and the
/// centrifugal acceleration together, as felt by something at rest on
/// the rotating earth.
pub fn normal_gravity(pos: DVec3) -> DVec3 {
    let a = WGS84.a;
    let b = a * (1.0 - WGS84.f);
    // Linear eccentricity: the distance of the foci from the centre.
    let e = (a * a - b * b).sqrt();
    let omega2 = ROTATION_RATE * ROTATION_RATE;

    // Ellipsoidal coordinates: u is the semi-minor axis of the confocal
    // ellipsoid through the point, beta its reduced latitude there.
    let rho = pos.x.hypot(pos.y);
    let d = pos.length_squared() - e * e;
    let u2 = 0.5 * d * (1.0 + (1.0 + 4.0 * e * e * pos.z * pos.z / (d * d)).sqrt());
    let u = u2.sqrt();
    let root = (u2 + e * e).sqrt();
    let beta = (pos.z * root).atan2(u * rho);
    let (sin_b, cos_b) = beta.sin_cos();
    let w = ((u2 + e * e * sin_b * sin_b) / (u2 + e * e)).sqrt();

    let q = |u: f64| 0.5 * ((1.0 + 3.0 * u * u / (e * e)) * (e / u).atan() - 3.0 * u / e);
    let q0 = q(b);
    let q_prime = 3.0 * (1.0 + u2 / (e * e)) * (1.0 - u / e * (e / u).atan()) - 1.0;

    // Components along increasing u and increasing beta.
    let gamma_u = -(GM / (u2 + e * e)
        + omega2 * a * a * e / (u2 + e * e) * q_prime / q0 * (0.5 * sin_b * sin_b - 1.0 / 6.0))
        / w
        + omega2 * u * cos_b * cos_b / w;
    let gamma_b = (omega2 * a * a / root * q(u) / q0 - omega2 * root) * sin_b * cos_b / w;

    // Into ECEF. At the poles the longitude is arbitrary and the
    // components that depend on it vanish.
    let (cos_l, sin_l) = if rho > 0.0 { (pos.x / rho, pos.y / rho) } else { (1.0, 0.0) };
    let along_u = DVec3::new(u * cos_b * cos_l / (w * root), u * cos_b * sin_l / (w * root), sin_b / w);
    let along_b = DVec3::new(-sin_b * cos_l / w, -sin_b * sin_l / w, u * cos_b / (w * root));
    along_u * gamma_u + along_b * gamma_b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Geodetic, ned_frame, to_ecef};

    /// Normal gravity on the ellipsoid by Somigliana's formula, TR8350.2
    /// equation 4-1, with the constants of its table 3.6: an independent
    /// route to the same quantity.
    fn somigliana(lat: f64) -> f64 {
        let gamma_e = 9.780_325_335_9;
        let k = 0.001_931_852_652_41;
        let e2 = 6.694_379_990_14e-3;
        let s2 = lat.sin().powi(2);
        gamma_e * (1.0 + k * s2) / (1.0 - e2 * s2).sqrt()
    }

    #[test]
    fn matches_published_gravity_at_the_equator_and_the_poles() {
        // TR8350.2 table 3.6.
        let equator = normal_gravity(to_ecef(Geodetic::from_degrees(0.0, 30.0, 0.0))).length();
        let pole = normal_gravity(to_ecef(Geodetic::from_degrees(90.0, 0.0, 0.0))).length();
        assert!((equator - 9.780_325_335_9).abs() < 1e-9, "{equator}");
        assert!((pole - 9.832_184_937_8).abs() < 1e-9, "{pole}");
    }

    #[test]
    fn matches_somigliana_on_the_ellipsoid_and_points_down() {
        for lat in [-80.0f64, -33.9, 0.0, 12.0, 37.46, 45.0, 60.0, 89.0] {
            for lon in [-122.1f64, 0.0, 151.2] {
                let g = Geodetic::from_degrees(lat, lon, 0.0);
                let gravity = normal_gravity(to_ecef(g));
                assert!((gravity.length() - somigliana(g.lat)).abs() < 1e-9, "{lat}: {}", gravity.length());
                // The ellipsoid is an equipotential: gravity is along its normal.
                let ned = ned_frame(g.lat, g.lon).conjugate() * gravity;
                assert!(ned.x.abs() < 1e-9 && ned.y.abs() < 1e-9, "{lat} {lon}: {ned}");
            }
        }
    }

    #[test]
    fn falls_off_with_height_as_published() {
        // TR8350.2 equation 4-3: the Taylor series in height, good to a
        // few parts per million of g at these heights.
        let (a, f) = (WGS84.a, WGS84.f);
        let m = ROTATION_RATE * ROTATION_RATE * a * a * (a * (1.0 - f)) / GM;
        for lat in [0.0f64, 37.46, 70.0] {
            for h in [1000.0, 10_000.0, 20_000.0] {
                let g = Geodetic::from_degrees(lat, 10.0, h);
                let series = somigliana(g.lat)
                    * (1.0 - 2.0 / a * (1.0 + f + m - 2.0 * f * g.lat.sin().powi(2)) * h + 3.0 * h * h / (a * a));
                let exact = normal_gravity(to_ecef(g));
                let down = (ned_frame(g.lat, g.lon).conjugate() * exact).z;
                assert!((down - series).abs() < 2e-5, "{lat} {h}: {down} against {series}");
            }
        }
        // Well above where the series holds, 400 km up at the equator,
        // against a point mass with the J2 term (1.082 63e-3, the
        // ellipsoid's dynamical form factor) less the centrifugal
        // acceleration.
        let r = a + 400_000.0;
        let expected = GM / (r * r) * (1.0 + 1.5 * 1.082_63e-3 * (a / r).powi(2)) - ROTATION_RATE * ROTATION_RATE * r;
        let high = normal_gravity(to_ecef(Geodetic::from_degrees(0.0, 0.0, 400_000.0))).length();
        assert!((high - expected).abs() < 1e-4, "{high} against {expected}");
    }
}
