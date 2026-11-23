//! Elevation data in the datums it is published in, read out as heights
//! above the WGS 84 ellipsoid at WGS 84 positions.

use geodesy::{Geodetic, wgs84_to_nad83};

use crate::source::Source;

/// Somewhere to get ground heights from.
pub trait Elevation {
    /// Heights above the WGS 84 ellipsoid, m, along a line of latitude at
    /// each of the given longitudes, all in degrees. NaN where there is
    /// no data.
    fn row(&self, lat: f64, lons: &[f64]) -> Result<Vec<f32>, String>;
}

fn uncovered(what: &str, lat: f64, lon: f64) -> String {
    format!("the {what} does not cover {lat}, {lon}")
}

/// Heights above the EGM2008 geoid at WGS 84 positions: the datums of
/// global models such as ETOPO 2022.
pub struct Wgs84Egm2008 {
    /// Heights above the geoid. Open ocean must already be at zero.
    pub heights: Source,
    /// EGM2008: the height of the geoid above the WGS 84 ellipsoid.
    pub geoid: Source,
}

impl Elevation for Wgs84Egm2008 {
    fn row(&self, lat: f64, lons: &[f64]) -> Result<Vec<f32>, String> {
        lons.iter()
            .map(|&lon| {
                let geoid = self
                    .geoid
                    .at(lat, lon)
                    .ok_or_else(|| uncovered("EGM2008 geoid model", lat, lon))?;
                Ok(self.heights.at(lat, lon).map_or(f32::NAN, |h| (h + geoid) as f32))
            })
            .collect()
    }
}

/// Heights above NAVD 88 at NAD 83(2011) positions: the datums of United
/// States data such as USGS 3DEP.
pub struct Nad83Navd88 {
    /// Heights above NAVD 88. Where several overlap the first wins.
    /// Water is marked, not measured: the sea is missing or exactly zero,
    /// and bays and estuaries are flattened to exactly zero.
    pub heights: Vec<Source>,
    /// GEOID18: the height of the NAVD 88 zero surface above the NAD 83
    /// ellipsoid.
    pub geoid18: Source,
    /// EGM2008: the height of sea level above the WGS 84 ellipsoid.
    pub sea_level: Source,
    /// Where to get heights that none of the sources has.
    pub fallback: Option<Box<dyn Elevation>>,
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

impl Elevation for Nad83Navd88 {
    fn row(&self, lat: f64, lons: &[f64]) -> Result<Vec<f32>, String> {
        let (Some(&west), Some(&east)) = (lons.first(), lons.last()) else {
            return Ok(Vec::new());
        };
        // The shift between the frames is a metre or so and changes by
        // millimetres across a row, so work it out at the ends and
        // interpolate between them.
        let ends = [west, east].map(|lon| wgs84_to_nad83(Geodetic::from_degrees(lat, lon, 0.0)));
        let mut heights = lons
            .iter()
            .map(|&lon| {
                let t = if east > west { (lon - west) / (east - west) } else { 0.0 };
                let nad_lat = lerp(ends[0].lat, ends[1].lat, t).to_degrees();
                let nad_lon = lerp(ends[0].lon, ends[1].lon, t).to_degrees();
                // What to add to a NAVD 88 height here for a height above
                // the WGS 84 ellipsoid: up to the NAD 83 ellipsoid, then
                // across to the WGS 84 one.
                let to_ellipsoid = self
                    .geoid18
                    .at(nad_lat, nad_lon)
                    .ok_or_else(|| uncovered("GEOID18 geoid model", nad_lat, nad_lon))?
                    - lerp(ends[0].height, ends[1].height, t);
                // Water is at sea level, which is about a metre from NAVD 88
                // zero, so the marker values must not be taken as heights.
                let sea = self
                    .sea_level
                    .at(lat, lon)
                    .ok_or_else(|| uncovered("EGM2008 geoid model", lat, lon))?
                    - to_ellipsoid;
                Ok(self
                    .heights
                    .iter()
                    .find_map(|s| {
                        s.at_with(nad_lat, nad_lon, |h| {
                            if h.is_nan() || h == 0.0 { sea } else { h as f64 }
                        })
                    })
                    .map_or(f32::NAN, |h| (h + to_ellipsoid) as f32))
            })
            .collect::<Result<Vec<f32>, String>>()?;

        if heights.iter().any(|h| h.is_nan()) {
            if let Some(fallback) = &self.fallback {
                for (height, other) in heights.iter_mut().zip(fallback.row(lat, lons)?) {
                    if height.is_nan() {
                        *height = other;
                    }
                }
            }
        }
        Ok(heights)
    }
}
