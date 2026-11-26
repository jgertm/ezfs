//! Conversions between reference frames.
//!
//! Map data is published in regional frames that are fixed to a tectonic
//! plate, not in WGS 84. The difference is a metre or two: small, but
//! systematic, so it is always converted, never ignored.

use glam::DVec3;

use crate::{GRS80, Geodetic, WGS84};

/// Milliarcseconds to radians.
const MAS: f64 = 4.848_136_81e-9;

/// The Helmert transformation from ITRF2014 to NAD 83(2011) at epoch
/// 2010.0, as published by the US National Geodetic Survey and used by
/// its HTDP tool. Rotations are counterclockwise positive.
/// <https://geodesy.noaa.gov/CORS/news/mycs2/mycs2.shtml>
///
/// The published transformation also has rates of change, for converting
/// at other epochs. NAD 83(2011) coordinates are defined at 2010.0 and so
/// is this simulation's frame, so the rates do not come into it.
fn itrf2014_to_nad83(p: DVec3) -> DVec3 {
    const T: DVec3 = DVec3::new(1.005_30, -1.909_21, -0.541_57);
    const R: DVec3 = DVec3::new(26.781_38 * MAS, -0.420_27 * MAS, 10.932_06 * MAS);
    const S: f64 = 0.368_91e-9;
    T + (1.0 + S) * p + DVec3::new(
        R.z * p.y - R.y * p.z,
        -R.z * p.x + R.x * p.z,
        R.y * p.x - R.x * p.y,
    )
}

/// The NAD 83(2011) coordinates of a WGS 84 position: latitude, longitude
/// and height above the GRS 80 ellipsoid.
///
/// NAD 83 is the frame of United States map data. It moves with the North
/// American plate and its origin is about two metres from the earth's
/// centre of mass, so its coordinates differ from WGS 84 by one to two
/// metres across the country.
pub fn wgs84_to_nad83(g: Geodetic) -> Geodetic {
    GRS80.from_ecef(itrf2014_to_nad83(WGS84.to_ecef(g)))
}

/// The WGS 84 coordinates of a NAD 83(2011) position: the inverse of
/// `wgs84_to_nad83`, found by applying the shift that function
/// gives at the answer. The shift changes by a tenth of a millimetre
/// per kilometre, so three rounds are exact to the last bits.
pub fn nad83_to_wgs84(nad: Geodetic) -> Geodetic {
    (0..3).fold(nad, |wgs, _| {
        let there = wgs84_to_nad83(wgs);
        Geodetic {
            lat: wgs.lat + nad.lat - there.lat,
            lon: wgs.lon + nad.lon - there.lon,
            height: wgs.height + nad.height - there.height,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reference values from PROJ 9.8.1:
    /// `cs2cs EPSG:7912 EPSG:6319` (ITRF2014 to NAD83(2011)) at 2010.0.
    #[test]
    fn matches_proj() {
        for ((lat, lon, height), (nad_lat, nad_lon, nad_height)) in [
            ((37.4611, -122.1150, 0.0), (37.461_096_567_9, -122.114_984_874_9, 0.534_602_600_1)),
            ((38.6, -121.0, 1000.0), (38.599_996_347_7, -120.999_984_818_9, 1000.541_139_614_8)),
            ((36.6, -123.0, -30.0), (36.599_996_735_7, -122.999_984_909_1, -29.472_389_547_2)),
        ] {
            let nad = wgs84_to_nad83(Geodetic::from_degrees(lat, lon, height));
            // A nanodegree is a tenth of a millimetre on the ground.
            assert!((nad.lat.to_degrees() - nad_lat).abs() < 2e-9, "lat {}", nad.lat.to_degrees());
            assert!((nad.lon.to_degrees() - nad_lon).abs() < 2e-9, "lon {}", nad.lon.to_degrees());
            assert!((nad.height - nad_height).abs() < 2e-4, "height {}", nad.height);
        }
    }

    #[test]
    fn the_shift_is_about_a_metre_in_california() {
        let wgs = Geodetic::from_degrees(37.4611, -122.1150, 0.0);
        let shift = WGS84.to_ecef(wgs).distance(GRS80.to_ecef(Geodetic {
            height: 0.0,
            ..wgs84_to_nad83(wgs)
        }));
        assert!((1.0..2.0).contains(&shift), "{shift} m");
    }

    #[test]
    fn the_way_back_from_nad83_undoes_the_way_there() {
        for (lat, lon, height) in [(37.4611, -122.1150, -30.0), (38.6, -121.0, 1000.0), (64.0, -150.0, 6000.0)] {
            let wgs = Geodetic::from_degrees(lat, lon, height);
            let back = nad83_to_wgs84(wgs84_to_nad83(wgs));
            assert!((back.lat - wgs.lat).abs() < 1e-14 && (back.lon - wgs.lon).abs() < 1e-14, "{lat} {lon}");
            assert!((back.height - wgs.height).abs() < 1e-8, "{}", back.height);
        }
    }
}
