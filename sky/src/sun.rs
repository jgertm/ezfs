//! Where the sun is.
//!
//! Meeus, "Astronomical Algorithms", 2nd ed. (1998), chapter 25, the
//! method of lower accuracy: the sun's geometric mean longitude and mean
//! anomaly, the equation of the centre, and the corrections for
//! nutation and aberration to give the apparent longitude. Good to 0.01
//! degree, a fiftieth of the sun's diameter, from 1900 to 2100.

use glam::DVec3;

use crate::frames::{Orientation, unit};

/// The astronomical unit, m (IAU 2012 Resolution B2).
pub const AU: f64 = 149_597_870_700.0;

/// The sun's apparent geocentric position, in ECEF axes, m. Light time
/// and aberration are in it, so it is where the sun is seen.
pub fn position(orientation: &Orientation) -> DVec3 {
    let t = orientation.t;
    let mean_longitude = 280.46646 + 36_000.76983 * t + 0.000_3032 * t * t;
    let anomaly = (357.52911 + 35_999.05029 * t - 0.000_1537 * t * t).to_radians();
    let eccentricity = 0.016_708_634 - 0.000_042_037 * t - 0.000_000_1267 * t * t;
    let centre = (1.914_602 - 0.004_817 * t - 0.000_014 * t * t) * anomaly.sin()
        + (0.019_993 - 0.000_101 * t) * (2.0 * anomaly).sin()
        + 0.000_289 * (3.0 * anomaly).sin();
    let true_anomaly = anomaly + centre.to_radians();
    let distance = 1.000_001_018 * (1.0 - eccentricity * eccentricity) / (1.0 + eccentricity * true_anomaly.cos());
    // Aberration, -20.4898" / R, and the nutation in longitude. Meeus
    // gives the nutation's main term alone; the orientation's is fuller.
    let aberration = -20.4898 / 3600.0 / distance;
    let longitude = (mean_longitude + centre + aberration).to_radians() + orientation.nutation_longitude;
    orientation.ecliptic_to_ecef() * unit(longitude, 0.0) * (distance * AU)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frames::{Orientation, ARCSECOND};
    use crate::time;

    /// Meeus example 25.a: 1992 October 13.0 TD, apparent right
    /// ascension 13h13m31.4s, declination -7°47'06", distance 0.99766 au.
    #[test]
    fn the_sun_is_where_meeus_puts_it() {
        let tt = time::utc(1992, 10, 13, 0, 0, 0.0);
        let utc = tt - time::tt_minus_utc(tt);
        let o = Orientation::at(utc);
        // Back from ECEF to the true equator of date.
        let v = o.equator_to_ecef().transpose() * position(&o);
        let ra = v.y.atan2(v.x).rem_euclid(std::f64::consts::TAU);
        let dec = (v.z / v.length()).asin();
        let expected_ra = (13.0 + 13.0 / 60.0 + 31.4 / 3600.0) * 15f64.to_radians();
        let expected_dec = -(7.0 + 47.0 / 60.0 + 6.0 / 3600.0f64).to_radians();
        assert!((ra - expected_ra).abs() < 2.0 * 15.0 * ARCSECOND, "{}", (ra - expected_ra) / ARCSECOND);
        assert!((dec - expected_dec).abs() < 10.0 * ARCSECOND, "{}", (dec - expected_dec) / ARCSECOND);
        assert!((v.length() / AU - 0.99766).abs() < 2e-5);
    }
}
