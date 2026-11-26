//! The sky: where the sun, the moon and the stars are at a given time
//! and place, how bright they are, and the atmosphere they are seen
//! through.
//!
//! Pure functions over plain data. Times are UTC as POSIX seconds
//! (`time`), positions are in the simulation's earth-fixed (ECEF) axes
//! (see the `geodesy` crate), lengths in metres, angles in radians.
//!
//! - `time`: UTC, TT and UT1, and calendar dates.
//! - `frames`: precession, nutation and the earth's rotation.
//! - `sun`, `moon`: their apparent positions.
//! - `stars`: the star catalogue the build makes, and how bright a star
//!   of a given magnitude is.
//! - `atmosphere`: the scattering and absorption of the air, from
//!   published spectra, for the renderer.

pub mod atmosphere;
pub mod day;
pub mod frames;
pub mod moon;
pub mod scattering;
pub mod stars;
pub mod sun;
pub mod time;

use glam::DVec3;

pub use frames::Orientation;

/// The illuminance of a star of visual magnitude 0 outside the
/// atmosphere, lx: 2.54e-6 (Allen's Astrophysical Quantities, 4th ed.,
/// 2000, section 15.1, which gives the zero point of the V magnitude as
/// 2.54e-6 lm m^-2).
pub const ZERO_MAGNITUDE_ILLUMINANCE: f64 = 2.54e-6;

/// The illuminance outside the atmosphere of something of visual
/// magnitude `magnitude`, lx.
pub fn illuminance_of_magnitude(magnitude: f64) -> f64 {
    ZERO_MAGNITUDE_ILLUMINANCE * 10f64.powf(-0.4 * magnitude)
}

/// The sun's radius, m: the nominal radius of IAU 2015 Resolution B3.
pub const SUN_RADIUS: f64 = 695_700_000.0;

/// The moon's mean radius, m (IAU Working Group on Cartographic
/// Coordinates and Rotational Elements, Archinal et al., Celestial
/// Mechanics and Dynamical Astronomy 130, 2018).
pub const MOON_RADIUS: f64 = 1_737_400.0;

/// The moon's mean distance, m, which its magnitudes are given at.
pub const MOON_MEAN_DISTANCE: f64 = 384_400_000.0;

/// The angular radius of a sphere of `radius` at `distance`, rad.
pub fn angular_radius(radius: f64, distance: f64) -> f64 {
    (radius / distance).min(1.0).asin()
}

/// The moon's illuminance outside the atmosphere, lx, at a phase angle
/// (rad) and distance (m): its visual magnitude by the law of Allen
/// (Astrophysical Quantities, 3rd ed., 1976, p. 144) as Krisciunas and
/// Schaefer give it ("A model of the brightness of moonlight", PASP 103,
/// 1033, 1991, equation 9), m = -12.73 + 0.026 |α| + 4e-9 α^4 with α in
/// degrees, at the mean distance. It leaves out the surge in brightness
/// within 7 degrees of full, and the earth's shadow in an eclipse.
pub fn moon_illuminance(phase_angle: f64, distance: f64) -> f64 {
    let a = phase_angle.to_degrees().abs().min(180.0);
    let magnitude = -12.73 + 0.026 * a + 4e-9 * a.powi(4);
    illuminance_of_magnitude(magnitude) * (MOON_MEAN_DISTANCE / distance).powi(2)
}

/// The integral over the disc of a sphere obeying the Lommel-Seeliger
/// law, at a phase angle (rad), relative to its value at full: Φ(α) = 1
/// - sin(α/2) tan(α/2) ln(cot(α/4)). The renderer shades the moon's disc
/// by that law, which gives the flat look of the full moon, and scales
/// it by `moon_illuminance` over this.
pub fn lommel_seeliger(phase_angle: f64) -> f64 {
    let a = phase_angle.abs().clamp(1e-9, std::f64::consts::PI - 1e-9);
    (1.0 - (a / 2.0).sin() * (a / 2.0).tan() * (1.0 / (a / 4.0).tan()).ln()).max(0.0)
}

/// The fraction of the sun's disc that the moon leaves uncovered, for
/// unit vectors towards them and their angular radii (rad): the area
/// outside the overlap of two circles, the sun's taken as even.
pub fn sun_uncovered(sun: DVec3, moon: DVec3, sun_radius: f64, moon_radius: f64) -> f64 {
    let d = sun.angle_between(moon);
    let (r, s) = (sun_radius, moon_radius);
    if d >= r + s {
        return 1.0;
    }
    if s >= r && d <= s - r {
        return 0.0;
    }
    if d <= r - s {
        return 1.0 - (s * s) / (r * r);
    }
    let a = ((d * d + r * r - s * s) / (2.0 * d * r)).clamp(-1.0, 1.0).acos();
    let b = ((d * d + s * s - r * r) / (2.0 * d * s)).clamp(-1.0, 1.0).acos();
    let overlap = r * r * a + s * s * b - 0.5 * ((-d + r + s) * (d + r - s) * (d - r + s) * (d + r + s)).max(0.0).sqrt();
    1.0 - overlap / (std::f64::consts::PI * r * r)
}

/// What is in the sky, seen from one place at one instant.
#[derive(Clone, Copy, Debug)]
pub struct Sky {
    /// Unit vectors from the observer towards the sun's and the moon's
    /// centres, in ECEF, as they would be seen without the atmosphere's
    /// refraction.
    pub sun: DVec3,
    pub moon: DVec3,
    /// Distances from the observer, m.
    pub sun_distance: f64,
    pub moon_distance: f64,
    /// The moon's phase angle, rad: the angle at the moon between the
    /// sun and the observer. 0 is full, π new.
    pub moon_phase_angle: f64,
    /// From the mean equator and equinox of J2000.0, which the star
    /// catalogue is in, to ECEF.
    pub celestial_to_ecef: glam::DMat3,
}

/// The sky from `observer` (ECEF, m) at `utc` (POSIX seconds).
pub fn sky(utc: f64, observer: DVec3) -> Sky {
    let orientation = Orientation::at(utc);
    let sun = sun::position(&orientation) - observer;
    let moon = moon::position(&orientation) - observer;
    let moon_phase_angle = (-moon).angle_between(sun - moon);
    Sky {
        sun: sun.normalize(),
        moon: moon.normalize(),
        sun_distance: sun.length(),
        moon_distance: moon.length(),
        moon_phase_angle,
        celestial_to_ecef: orientation.j2000_to_ecef(),
    }
}

/// How far refraction lifts something seen at `elevation` (rad, above
/// the observer's level) through air at `pressure` (Pa) and
/// `temperature` (K), rad.
///
/// Sæmundsson's formula for refraction at sea level (Sky and Telescope
/// 72, 1986, p. 70), as Meeus, "Astronomical Algorithms", 2nd ed.,
/// equation 16.4, gives it, scaled by the density of the air at the
/// observer relative to 1010 mbar and 10 °C, as Meeus recommends.
///
/// It is for an observer looking up through the whole atmosphere. Below
/// one degree under the level it is held at its value there, about
/// 0.65 degrees at sea level: from an aircraft, light from below the
/// level comes through denser air than the observer's, and this does
/// not follow it there.
pub fn refraction(elevation: f64, pressure: f64, temperature: f64) -> f64 {
    let h = elevation.to_degrees().max(-1.0);
    let arcminutes = 1.02 / (h + 10.3 / (h + 5.11)).to_radians().tan();
    let scale = (pressure / 101_000.0) * (283.0 / temperature);
    (arcminutes / 60.0).to_radians() * scale
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A direction from an observer, as azimuth from north towards east
    /// and elevation above the ellipsoid's tangent plane, degrees.
    fn az_el(observer: geodesy::Geodetic, dir: DVec3) -> (f64, f64) {
        let ned = geodesy::ned_frame(observer.lat, observer.lon).inverse() * dir;
        (ned.y.atan2(ned.x).to_degrees().rem_euclid(360.0), (-ned.z).asin().to_degrees())
    }

    /// The angle between two directions given as azimuth and elevation,
    /// degrees.
    fn separation((az1, el1): (f64, f64), (az2, el2): (f64, f64)) -> f64 {
        let v = |az: f64, el: f64| frames::unit(-az.to_radians(), el.to_radians());
        v(az1, el1).angle_between(v(az2, el2)).to_degrees()
    }

    /// Apparent, airless, topocentric azimuth and elevation of the sun
    /// and the moon from JPL Horizons (https://ssd.jpl.nasa.gov/horizons,
    /// ephemeris DE441, queried 2026-11-25 with QUANTITIES=4,20,
    /// APPARENT=AIRLESS, CENTER=coord@399 with geodetic site
    /// coordinates), and the observer-to-target distance in au.
    ///
    /// Each row: east longitude and latitude in degrees, height above
    /// the WGS 84 ellipsoid in km, the UTC time, then the sun's azimuth,
    /// elevation and distance, then the moon's.
    #[allow(clippy::type_complexity)]
    const HORIZONS: [(f64, f64, f64, (i64, u32, u32, u32, u32), (f64, f64, f64), (f64, f64, f64)); 8] = [
        (-122.115, 37.461, 0.0, (2026, 11, 25, 12, 0), (90.521145093, -35.040007146, 0.98714526428689), (270.525457853, 47.575086333, 0.00237128327963)),
        (151.21, -33.87, 0.05, (2024, 3, 20, 0, 0), (46.805819857, 45.622863153, 0.99579744699805), (108.297988462, -67.926005806, 0.00271894363371)),
        (18.96, 69.65, 0.0, (2025, 6, 21, 12, 0), (203.249968590, 42.491916671, 1.01620283316357), (263.150670197, 19.590893235, 0.00242538011173)),
        (-78.47, -0.18, 2.85, (2000, 1, 1, 12, 0), (113.368365145, 9.916475199, 0.98332028460680), (118.476228101, 66.650725002, 0.00265077937145)),
        (7.0, 45.0, 10.0, (2030, 9, 1, 18, 30), (285.987555361, -4.388733391, 1.00920236312518), (238.999855552, 8.507067287, 0.00248140496794)),
        (-122.18, 46.2, 0.0, (1980, 5, 18, 15, 32), (91.212923400, 28.962047536, 1.01175090974284), (51.009504055, -9.287668381, 0.00258473829961)),
        (-122.115, 37.461, 0.0, (2026, 11, 26, 4, 0), (270.704764842, -36.879458463, 0.98702497025728), (71.432039769, 21.269277474, 0.00238676224549)),
        // The total eclipse of 2027 August 2, partial from London.
        (-0.5, 51.5, 0.0, (2027, 8, 2, 10, 7), (133.314838378, 48.627389530, 1.01487939710630), (133.140750029, 48.039814167, 0.00235709568383)),
    ];

    #[test]
    fn the_sun_and_the_moon_are_where_jpl_horizons_puts_them() {
        let mut worst = (0.0f64, 0.0f64);
        for (lon, lat, height, (y, mo, d, h, mi), sun, moon) in HORIZONS {
            let observer = geodesy::Geodetic::from_degrees(lat, lon, height * 1000.0);
            let sky = sky(time::utc(y, mo, d, h, mi, 0.0), geodesy::to_ecef(observer));
            let sun_off = separation(az_el(observer, sky.sun), (sun.0, sun.1));
            let moon_off = separation(az_el(observer, sky.moon), (moon.0, moon.1));
            worst = (worst.0.max(sun_off), worst.1.max(moon_off));
            assert!(sun_off < 0.01, "sun {y}-{mo}-{d}: {sun_off} degrees off");
            // The moon moves its own diameter in an hour.
            assert!(moon_off < 0.01, "moon {y}-{mo}-{d}: {moon_off} degrees off");
            assert!((sky.sun_distance / sun::AU / sun.2 - 1.0).abs() < 1e-4);
            assert!((sky.moon_distance / sun::AU / moon.2 - 1.0).abs() < 1e-4, "{}", sky.moon_distance / sun::AU / moon.2);
        }
        println!("worst: sun {} degrees, moon {} degrees", worst.0, worst.1);
    }

    #[test]
    fn the_moon_is_full_opposite_the_sun_and_new_beside_it() {
        // The total lunar eclipse of 2025 September 7, greatest at
        // 18:11 UTC; the solar eclipse of 2027 August 2 at 10:07 UTC.
        let full = sky(time::utc(2025, 9, 7, 18, 11, 0.0), geodesy::to_ecef(geodesy::Geodetic::from_degrees(0.0, 80.0, 0.0)));
        assert!(full.moon_phase_angle.to_degrees() < 1.5, "{}", full.moon_phase_angle.to_degrees());
        let new = sky(time::utc(2027, 8, 2, 10, 7, 0.0), geodesy::to_ecef(geodesy::Geodetic::from_degrees(25.7, 32.6, 0.0)));
        assert!(new.moon_phase_angle.to_degrees() > 179.0, "{}", new.moon_phase_angle.to_degrees());
    }

    #[test]
    fn refraction_at_the_horizon_is_about_half_a_degree() {
        // Sæmundsson: 29 arcminutes for a true elevation of 0, about one at 45 degrees.
        let at = |degrees: f64| refraction(degrees.to_radians(), 101_000.0, 283.0).to_degrees();
        assert!((at(0.0) - 0.4845).abs() < 0.01, "{}", at(0.0));
        assert!((at(45.0) * 60.0 - 1.0).abs() < 0.05);
        assert!((at(90.0)).abs() < 1e-4);
    }

    /// The Lommel-Seeliger disc integral, worked out by summing over the
    /// disc, matches its closed form.
    #[test]
    fn the_moon_s_disc_integrates_to_its_phase_law() {
        for degrees in [0.0f64, 30.0, 60.0, 90.0, 120.0, 150.0] {
            let a = degrees.to_radians();
            let sun = DVec3::new(a.sin(), 0.0, a.cos());
            let n = 800;
            let mut sum = 0.0;
            for i in 0..n {
                for j in 0..n {
                    let x = (i as f64 + 0.5) / n as f64 * 2.0 - 1.0;
                    let y = (j as f64 + 0.5) / n as f64 * 2.0 - 1.0;
                    if x * x + y * y < 1.0 {
                        let normal = DVec3::new(x, y, (1.0 - x * x - y * y).sqrt());
                        let (mu0, mu) = (normal.dot(sun), normal.z);
                        if mu0 > 0.0 {
                            sum += mu0 / (mu0 + mu) * (2.0 / n as f64).powi(2);
                        }
                    }
                }
            }
            let full = std::f64::consts::PI / 2.0;
            assert!((sum / full - lommel_seeliger(a)).abs() < 0.01, "{degrees}: {} {}", sum / full, lommel_seeliger(a));
        }
    }

    #[test]
    fn the_full_moon_lights_a_third_of_a_lux() {
        let full = moon_illuminance(0.0, MOON_MEAN_DISTANCE);
        assert!((full - 0.30).abs() < 0.02, "{full}");
        assert!(moon_illuminance(90f64.to_radians(), MOON_MEAN_DISTANCE) < 0.1 * full);
    }

    #[test]
    fn the_moon_covers_the_sun() {
        let r = 0.00465;
        let at = |degrees: f64| DVec3::new(degrees.to_radians().sin(), 0.0, degrees.to_radians().cos());
        assert_eq!(sun_uncovered(at(0.0), at(1.0), r, r), 1.0);
        assert_eq!(sun_uncovered(at(0.0), at(0.0), r, r * 1.01), 0.0);
        // Equal discs a radius apart overlap by 2π/3 - √3/2 of r².
        let part = sun_uncovered(at(0.0), at(r.to_degrees()), r, r);
        let expected = 1.0 - (2.0 * std::f64::consts::PI / 3.0 - 3f64.sqrt() / 2.0) / std::f64::consts::PI;
        assert!((part - expected).abs() < 1e-6, "{part} {expected}");
        let annular = sun_uncovered(at(0.0), at(0.0), r, r * 0.5);
        assert!((annular - 0.75).abs() < 1e-9);
    }

    #[test]
    fn a_first_magnitude_star_lights_a_microlux() {
        assert!((illuminance_of_magnitude(0.0) - 2.54e-6).abs() < 1e-12);
        assert!((illuminance_of_magnitude(5.0) / illuminance_of_magnitude(0.0) - 0.01).abs() < 1e-9);
    }
}
