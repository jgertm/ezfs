//! Map projections: the way between latitude and longitude on an
//! ellipsoid and the eastings and northings survey data arrives in.

use crate::Ellipsoid;

/// A Transverse Mercator projection of an ellipsoid.
#[derive(Clone, Copy, Debug)]
pub struct TransverseMercator {
    pub ellipsoid: Ellipsoid,
    /// Longitude of the central meridian, radians.
    pub central_meridian: f64,
    /// Scale on the central meridian.
    pub scale: f64,
    pub false_easting: f64,
    pub false_northing: f64,
}

/// Krüger's series as the IOGP gives them ("Coordinate Conversions and
/// Transformations including Formulas", Geomatics Guidance Note 7 part
/// 2, section 3.5.3.1, the "JHS formulas"), to the fourth power of the
/// third flattening: good to a fraction of a millimetre within 4000 km
/// of the central meridian. The latitude of origin is the equator, as
/// in every UTM zone.
impl TransverseMercator {
    fn n(&self) -> f64 {
        self.ellipsoid.f / (2.0 - self.ellipsoid.f)
    }

    /// The radius of the sphere the meridian's length is that of, m.
    fn b(&self) -> f64 {
        let n = self.n();
        self.ellipsoid.a / (1.0 + n) * (1.0 + n * n / 4.0 + n.powi(4) / 64.0)
    }

    /// Easting and northing of a latitude and longitude, radians, m.
    pub fn forward(&self, lat: f64, lon: f64) -> (f64, f64) {
        let n = self.n();
        let h = [
            n / 2.0 - 2.0 / 3.0 * n.powi(2) + 5.0 / 16.0 * n.powi(3) + 41.0 / 180.0 * n.powi(4),
            13.0 / 48.0 * n.powi(2) - 3.0 / 5.0 * n.powi(3) + 557.0 / 1440.0 * n.powi(4),
            61.0 / 240.0 * n.powi(3) - 103.0 / 140.0 * n.powi(4),
            49561.0 / 161280.0 * n.powi(4),
        ];
        let e = self.ellipsoid.e2().sqrt();
        let q = lat.tan().asinh() - e * (e * lat.sin()).atanh();
        let beta = q.sinh().atan();
        let eta0 = (beta.cos() * (lon - self.central_meridian).sin()).atanh();
        let xi0 = (beta.sin() * eta0.cosh()).asin();
        let (mut xi, mut eta) = (xi0, eta0);
        for (i, h) in h.iter().enumerate() {
            let k = 2.0 * (i + 1) as f64;
            xi += h * (k * xi0).sin() * (k * eta0).cosh();
            eta += h * (k * xi0).cos() * (k * eta0).sinh();
        }
        let scale = self.scale * self.b();
        (self.false_easting + scale * eta, self.false_northing + scale * xi)
    }

    /// Latitude and longitude of an easting and northing, radians.
    pub fn inverse(&self, easting: f64, northing: f64) -> (f64, f64) {
        let n = self.n();
        let h = [
            n / 2.0 - 2.0 / 3.0 * n.powi(2) + 37.0 / 96.0 * n.powi(3) - 1.0 / 360.0 * n.powi(4),
            1.0 / 48.0 * n.powi(2) + 1.0 / 15.0 * n.powi(3) - 437.0 / 1440.0 * n.powi(4),
            17.0 / 480.0 * n.powi(3) - 37.0 / 840.0 * n.powi(4),
            4397.0 / 161280.0 * n.powi(4),
        ];
        let scale = self.scale * self.b();
        let eta1 = (easting - self.false_easting) / scale;
        let xi1 = (northing - self.false_northing) / scale;
        let (mut xi0, mut eta0) = (xi1, eta1);
        for (i, h) in h.iter().enumerate() {
            let k = 2.0 * (i + 1) as f64;
            xi0 -= h * (k * xi1).sin() * (k * eta1).cosh();
            eta0 -= h * (k * xi1).cos() * (k * eta1).sinh();
        }
        let beta = (xi0.sin() / eta0.cosh()).asin();
        let q1 = beta.tan().asinh();
        // The isometric latitude has no closed inverse; this converges
        // by a factor of e squared a round.
        let e = self.ellipsoid.e2().sqrt();
        let q = (0..8).fold(q1, |q, _| q1 + e * (e * q.tanh()).atanh());
        (q.sinh().atan(), self.central_meridian + (eta0.tanh() / beta.cos()).asin())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GRS80, WGS84};

    /// Zone `zone` of the Universal Transverse Mercator grid: six degrees
    /// wide, zone 1 from 180 to 174 west, scale 0.9996 on its central
    /// meridian, 500 km false easting, and 10,000 km false northing south
    /// of the equator. Defense Mapping Agency TM 8358.2 (1989), chapter 2.
    fn utm(ellipsoid: Ellipsoid, zone: u8, south: bool) -> TransverseMercator {
        TransverseMercator {
            ellipsoid,
            central_meridian: (zone as f64 * 6.0 - 183.0).to_radians(),
            scale: 0.9996,
            false_easting: 500_000.0,
            false_northing: if south { 10_000_000.0 } else { 0.0 },
        }
    }

    /// Reference values from PROJ 9.8.1: `cs2cs EPSG:6318 EPSG:6339`
    /// (NAD 83(2011) to its UTM zone 10N) and `cs2cs EPSG:4326
    /// EPSG:32756` (WGS 84 to UTM zone 56S).
    #[test]
    fn transverse_mercator_matches_proj() {
        let zone10 = utm(GRS80, 10, false);
        for ((lat, lon), (easting, northing)) in [
            ((37.4979, -122.1300), (576_902.290_754, 4_150_463.789_881)),
            ((37.514_071_6, -122.108_339_7), (578_799.957_686, 4_152_275.887_910)),
            ((37.0, -126.0), (233_037.879_829, 4_099_080.693_338)),
            ((64.5, -120.0), (644_067.374_741, 7_156_137.790_339)),
        ] {
            let (e, n) = zone10.forward(f64::to_radians(lat), f64::to_radians(lon));
            assert!((e - easting).abs() < 2e-6 && (n - northing).abs() < 2e-6, "{lat} {lon}: {e} {n}");
            // A nanodegree is a tenth of a millimetre on the ground.
            let (back_lat, back_lon) = zone10.inverse(easting, northing);
            assert!((back_lat.to_degrees() - lat).abs() < 1e-10, "{lat}: {}", back_lat.to_degrees());
            assert!((back_lon.to_degrees() - lon).abs() < 1e-10, "{lon}: {}", back_lon.to_degrees());
        }
        let (e, n) = utm(WGS84, 56, true).forward(f64::to_radians(-33.9461), f64::to_radians(151.1772));
        assert!((e - 331_551.344_786).abs() < 2e-6 && (n - 6_242_323.750_920).abs() < 2e-6, "{e} {n}");

        // And the other way, `cs2cs EPSG:6339 EPSG:6318`.
        let (lat, lon) = zone10.inverse(576_901.290, 4_150_467.808);
        assert!((lat.to_degrees() - 37.497_936_297_19).abs() < 1e-10, "{}", lat.to_degrees());
        assert!((lon.to_degrees() + 122.130_010_900_24).abs() < 1e-10, "{}", lon.to_degrees());
    }
}
