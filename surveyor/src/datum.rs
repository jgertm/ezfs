//! The coordinate systems survey data arrives in, and the way from them
//! to WGS 84.
//!
//! Lidar of the United States is delivered as eastings and northings of
//! a Transverse Mercator projection of NAD 83, with NAVD 88 heights.
//! Getting to the simulation's frame takes three steps, none of them
//! skipped:
//!
//! 1. The projection, undone: latitude and longitude on NAD 83's
//!    ellipsoid, GRS 80.
//! 2. The geoid model the heights were made with, added back: the
//!    height above that ellipsoid.
//! 3. NAD 83 to WGS 84, the inverse of `geodesy::wgs84_to_nad83`: about
//!    1.4 m in California.
//!
//! This belongs in `geodesy`, beside the transformation it inverts. It
//! is here for now because `geodesy` is compiled into the page and the
//! tiler, and a change to it draws every picture and cuts every tile
//! again.

use geodesy::{Ellipsoid, GRS80, Geodetic, wgs84_to_nad83};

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

/// The WGS 84 coordinates of a NAD 83(2011) position: the inverse of
/// `geodesy::wgs84_to_nad83`, found by applying the shift that function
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

/// Which adjustment of NAD 83 a survey's coordinates are in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nad83 {
    /// NAD 83(2011) at epoch 2010.0: the frame `geodesy` transforms.
    Adjustment2011,
    /// NAD 83(NSRS2007), epoch 2007.0 in California. Read as the 2011
    /// adjustment, which it is not: the two differ by what the ground
    /// moved in three years and by the readjustment, up to about a
    /// decimetre along the San Andreas system and a couple of
    /// centimetres in height. The National Geodetic Survey publishes
    /// the difference as grids (NADCON 5) and not as a formula; they
    /// are not in the build. A survey in this frame may check heights
    /// of something near level, as the 2010 survey checks a bridge
    /// deck, and must not place anything. README, "What is still
    /// simplified".
    Nsrs2007,
}

/// A survey's coordinate system: a UTM zone of NAD 83 with NAVD 88
/// heights in metres.
#[derive(Clone, Copy, Debug)]
pub struct SurveyCrs {
    pub adjustment: Nad83,
    pub projection: TransverseMercator,
}

/// Reads a coordinate system from the WKT a LAS file carries, and
/// refuses anything but what `SurveyCrs` can be: a compound system of a
/// Transverse Mercator projection of NAD 83 in metres with NAVD 88
/// heights in metres.
pub fn parse_wkt(wkt: &str) -> Result<(SurveyCrs, String), String> {
    // The name is the first quoted string; parameters are
    // `PARAMETER["name",value]`.
    let name = wkt.split('"').nth(1).ok_or("a coordinate system without a name")?.to_string();
    let parameter = |key: &str| -> Result<f64, String> {
        let at = wkt
            .find(&format!("PARAMETER[\"{key}\","))
            .ok_or(format!("{name}: no {key}"))?;
        let rest = &wkt[at..];
        let value = &rest[rest.find(',').unwrap() + 1..rest.find(']').ok_or("unclosed parameter")?];
        value.trim().parse().map_err(|_| format!("{name}: {key} is {value}"))
    };
    let adjustment = if name.starts_with("NAD83(2011) / UTM zone") {
        Nad83::Adjustment2011
    } else if name.starts_with("NAD83(NSRS2007) / UTM zone") {
        Nad83::Nsrs2007
    } else {
        return Err(format!("{name}: not a UTM zone of NAD 83(2011) or NAD 83(NSRS2007)"));
    };
    for (what, needle) in [
        ("a Transverse Mercator projection", "PROJECTION[\"Transverse_Mercator\"]"),
        ("on GRS 80", "SPHEROID[\"GRS 1980\",6378137,298.257222101"),
        ("with NAVD 88 heights", "VERT_DATUM[\"North American Vertical Datum 1988\""),
    ] {
        if !wkt.contains(needle) {
            return Err(format!("{name}: not {what}"));
        }
    }
    // Both the eastings and the heights must be in metres: a foot is
    // the other unit United States surveys use.
    if wkt.matches("UNIT[\"metre\",1").count() < 2 || wkt.contains("foot") {
        return Err(format!("{name}: not in metres throughout"));
    }
    if parameter("latitude_of_origin")? != 0.0 {
        return Err(format!("{name}: its latitude of origin is not the equator"));
    }
    Ok((
        SurveyCrs {
            adjustment,
            projection: TransverseMercator {
                ellipsoid: GRS80,
                central_meridian: parameter("central_meridian")?.to_radians(),
                scale: parameter("scale_factor")?,
                false_easting: parameter("false_easting")?,
                false_northing: parameter("false_northing")?,
            },
        },
        name,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use geodesy::WGS84;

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

    #[test]
    fn the_way_back_from_nad83_undoes_the_way_there() {
        for (lat, lon, height) in [(37.4611, -122.1150, -30.0), (38.6, -121.0, 1000.0), (64.0, -150.0, 6000.0)] {
            let wgs = Geodetic::from_degrees(lat, lon, height);
            let back = nad83_to_wgs84(wgs84_to_nad83(wgs));
            assert!((back.lat - wgs.lat).abs() < 1e-14 && (back.lon - wgs.lon).abs() < 1e-14, "{lat} {lon}");
            assert!((back.height - wgs.height).abs() < 1e-8, "{}", back.height);
        }
    }

    const UTM10: &str = "COMPD_CS[\"NAD83(2011) / UTM zone 10N + NAVD88 height\",PROJCS[\"NAD83(2011) / UTM zone 10N\",\
        GEOGCS[\"NAD83(2011)\",DATUM[\"NAD83_National_Spatial_Reference_System_2011\",\
        SPHEROID[\"GRS 1980\",6378137,298.257222101,AUTHORITY[\"EPSG\",\"7019\"]],AUTHORITY[\"EPSG\",\"1116\"]],\
        PRIMEM[\"Greenwich\",0],UNIT[\"degree\",0.0174532925199433]],PROJECTION[\"Transverse_Mercator\"],\
        PARAMETER[\"latitude_of_origin\",0],PARAMETER[\"central_meridian\",-123],PARAMETER[\"scale_factor\",0.9996],\
        PARAMETER[\"false_easting\",500000],PARAMETER[\"false_northing\",0],UNIT[\"metre\",1,AUTHORITY[\"EPSG\",\"9001\"]]],\
        VERT_CS[\"NAVD88 height\",VERT_DATUM[\"North American Vertical Datum 1988\",2005],UNIT[\"metre\",1]]]";

    #[test]
    fn a_files_coordinate_system_is_read_or_refused() {
        let (crs, name) = parse_wkt(UTM10).unwrap();
        assert_eq!(name, "NAD83(2011) / UTM zone 10N + NAVD88 height");
        assert_eq!(crs.adjustment, Nad83::Adjustment2011);
        let (found, zone) = (crs.projection, utm(GRS80, 10, false));
        assert_eq!(
            (found.ellipsoid.a, found.ellipsoid.f, found.central_meridian, found.scale, found.false_easting, found.false_northing),
            (zone.ellipsoid.a, zone.ellipsoid.f, zone.central_meridian, zone.scale, zone.false_easting, zone.false_northing)
        );

        let older = UTM10.replace("NAD83(2011)", "NAD83(NSRS2007)");
        assert_eq!(parse_wkt(&older).unwrap().0.adjustment, Nad83::Nsrs2007);

        for (from, to) in [
            ("NAD83(2011) / UTM", "NAD83(HARN) / UTM"),
            ("UNIT[\"metre\",1]]]", "UNIT[\"US survey foot\",0.3048006096012192]]]"),
            ("North American Vertical Datum 1988", "National Geodetic Vertical Datum 1929"),
            ("Transverse_Mercator", "Lambert_Conformal_Conic_2SP"),
            ("PARAMETER[\"central_meridian\",-123],", ""),
        ] {
            assert!(parse_wkt(&UTM10.replace(from, to)).is_err(), "{to} was accepted");
        }
    }
}
