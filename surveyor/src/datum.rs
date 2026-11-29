//! The coordinate systems survey data arrives in, and the way from them
//! to WGS 84.
//!
//! Lidar of the United States is delivered as eastings and northings of
//! a Transverse Mercator projection of NAD 83, with NAVD 88 heights.
//! Getting to the simulation's frame takes three steps, none of them
//! skipped:
//!
//! 1. The projection, undone: latitude and longitude on NAD 83's
//!    ellipsoid, GRS 80 (`geodesy::TransverseMercator`).
//! 2. The geoid model the heights were made with, added back: the
//!    height above that ellipsoid.
//! 3. NAD 83 to WGS 84, `geodesy::nad83_to_wgs84`: about 1.4 m in
//!    California.
//!
//! What is here is reading which of those a file's own description of
//! its coordinate system asks for.

use geodesy::{GRS80, TransverseMercator};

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
    /// the difference as grids (NADCON5). The hall surveyor applies
    /// the horizontal adjustment before using GEOID18. An unadjusted
    /// survey can check heights on near-level surfaces, as the 2010
    /// bridge check does. Placement requires the adjustment. README,
    /// "What is still simplified".
    Nsrs2007,
}

/// A survey's coordinate system: a UTM zone of NAD 83 with NAVD 88
/// heights in metres; or USGS's point clouds as Web Mercator
/// (`parse_geotiff`).
#[derive(Clone, Copy, Debug)]
pub struct SurveyCrs {
    pub adjustment: Nad83,
    pub projection: Projection,
}

/// The way a survey's grid is laid on its datum's latitude and
/// longitude.
#[derive(Clone, Copy, Debug)]
pub enum Projection {
    TransverseMercator(TransverseMercator),
    /// "Popular Visualisation Pseudo Mercator", EPSG:3857: a sphere's
    /// Mercator, of radius 6,378,137 m, laid on the ellipsoid's
    /// latitude and longitude as though they were the sphere's (IOGP,
    /// "Coordinate Conversions and Transformations including
    /// Formulas", Guidance Note 7 part 2, section 3.5.1.1).
    WebMercator,
}

/// The sphere's radius of `Projection::WebMercator`, m: WGS 84's
/// semi-major axis.
const WEB_MERCATOR_RADIUS: f64 = 6_378_137.0;

impl Projection {
    /// Easting and northing of a latitude and longitude, radians.
    pub fn forward(&self, lat: f64, lon: f64) -> (f64, f64) {
        match self {
            Projection::TransverseMercator(tm) => tm.forward(lat, lon),
            Projection::WebMercator => (WEB_MERCATOR_RADIUS * lon, WEB_MERCATOR_RADIUS * (std::f64::consts::FRAC_PI_4 + lat / 2.0).tan().ln()),
        }
    }

    /// Latitude and longitude, radians, of an easting and northing.
    pub fn inverse(&self, easting: f64, northing: f64) -> (f64, f64) {
        match self {
            Projection::TransverseMercator(tm) => tm.inverse(easting, northing),
            Projection::WebMercator => (
                std::f64::consts::FRAC_PI_2 - 2.0 * (-northing / WEB_MERCATOR_RADIUS).exp().atan(),
                easting / WEB_MERCATOR_RADIUS,
            ),
        }
    }
}

/// The name USGS's point clouds give their coordinate system in the
/// GeoTIFF keys of each file (`GeoAsciiParamsTag`, LAS record 34737),
/// those of the Entwine Point Tiles of s3://usgs-lidar-public.
pub const USGS_EPT: &str = "WGS 84 / Pseudo-Mercator|WGS 84|";

/// Reads a coordinate system from the GeoTIFF names a LAS 1.2 file
/// carries instead of WKT: only USGS's point clouds' (`USGS_EPT`).
/// They are the counties' NAD 83(2011) surveys with their NAVD 88
/// heights in metres, laid on Web Mercator as though NAD 83 were WGS
/// 84, which they are not: so read, they are NAD 83(2011), as
/// `//surveyor:usgs_ept_test` finds them against NOAA's survey of the
/// same streets (README, "Buildings").
pub fn parse_geotiff(ascii: &str) -> Result<(SurveyCrs, String), String> {
    if ascii.trim_end_matches('\0') != USGS_EPT {
        return Err(format!("{ascii:?}: not the Web Mercator of USGS's point clouds"));
    }
    Ok((SurveyCrs { adjustment: Nad83::Adjustment2011, projection: Projection::WebMercator }, "USGS point cloud, Web Mercator of NAD 83(2011)".to_string()))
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
            projection: Projection::TransverseMercator(TransverseMercator {
                ellipsoid: GRS80,
                central_meridian: parameter("central_meridian")?.to_radians(),
                scale: parameter("scale_factor")?,
                false_easting: parameter("false_easting")?,
                false_northing: parameter("false_northing")?,
            }),
        },
        name,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use geodesy::Ellipsoid;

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
        let Projection::TransverseMercator(found) = crs.projection else { panic!("a Transverse Mercator") };
        let zone = utm(GRS80, 10, false);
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
