//! Elevation data in the datums it is published in, read out as heights
//! above the WGS 84 ellipsoid at WGS 84 positions.

use geodesy::{Geodetic, wgs84_to_nad83};

use std::path::{Path, PathBuf};

use crate::source::{self, Bounds, Source, covering};

/// A survey in the United States' datums, cut to `bounds`.
pub fn survey(
    sources: &[PathBuf],
    geoid18: &Path,
    egm2008: &Path,
    fallback: Option<Box<dyn Elevation>>,
    bounds: Bounds,
) -> Result<Nad83Navd88, String> {
    Ok(Nad83Navd88 {
        heights: sources
            .iter()
            .map(|path| source::load(path, bounds))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect(),
        geoid18: covering(geoid18, bounds)?,
        sea_level: covering(egm2008, bounds)?,
        fallback,
    })
}

/// The surface along a line of latitude.
pub struct Row {
    /// Heights above the WGS 84 ellipsoid, m. NaN where there is no data.
    pub heights: Vec<f32>,
    /// How much of the surface is water, from 0 to 1, as far as the
    /// source itself says: a relief model's ocean and lakes. A survey
    /// says nothing, and `hydro` works it out.
    pub water: Vec<f32>,
    /// Sea level, the EGM2008 geoid, above the WGS 84 ellipsoid, m.
    pub sea: Vec<f32>,
    /// Whether the height is from a survey fine enough to say where a
    /// water's edge is, and not from a relief model kilometres coarse.
    pub surveyed: Vec<bool>,
}

/// Somewhere to get the surface from.
pub trait Elevation {
    /// The surface along a line of latitude at each of the given
    /// longitudes, all in degrees.
    fn row(&self, lat: f64, lons: &[f64]) -> Result<Row, String>;
}

fn uncovered(what: &str, lat: f64, lon: f64) -> String {
    format!("the {what} does not cover {lat}, {lon}")
}

/// Heights above the EGM2008 geoid at WGS 84 positions: the datums of
/// global models such as ETOPO 2022.
pub struct Wgs84Egm2008 {
    /// Heights above the geoid, with water at its surface.
    pub heights: Source,
    /// 1 where a cell of `heights` is water and 0 where it is not.
    pub water: Source,
    /// EGM2008: the height of the geoid above the WGS 84 ellipsoid.
    pub geoid: Source,
}

impl Elevation for Wgs84Egm2008 {
    fn row(&self, lat: f64, lons: &[f64]) -> Result<Row, String> {
        let sea = lons
            .iter()
            .map(|&lon| self.geoid.at(lat, lon).ok_or_else(|| uncovered("EGM2008 geoid model", lat, lon)))
            .collect::<Result<Vec<f64>, String>>()?;
        let heights = lons
            .iter()
            .zip(&sea)
            .map(|(&lon, geoid)| self.heights.at(lat, lon).map_or(f32::NAN, |h| (h + geoid) as f32))
            .collect();
        let water = lons
            .iter()
            .map(|&lon| self.water.at(lat, lon).unwrap_or(0.0) as f32)
            .collect();
        Ok(Row {
            heights,
            water,
            sea: sea.into_iter().map(|s| s as f32).collect(),
            surveyed: vec![false; lons.len()],
        })
    }
}

/// Heights above NAVD 88 at NAD 83(2011) positions: the datums of United
/// States data such as USGS 3DEP.
pub struct Nad83Navd88 {
    /// Heights above NAVD 88. Where several overlap the first wins.
    /// Nothing in them says what is water. Older parts have the sea
    /// missing or at exactly zero; newer ones, from lidar, have each
    /// water flattened at whatever level the survey met it, and tidal
    /// mud as the bare earth it was at that hour. `hydro` settles what
    /// is water; a height here is a height.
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
    fn row(&self, lat: f64, lons: &[f64]) -> Result<Row, String> {
        let (Some(&west), Some(&east)) = (lons.first(), lons.last()) else {
            return Ok(Row {
                heights: Vec::new(),
                water: Vec::new(),
                sea: Vec::new(),
                surveyed: Vec::new(),
            });
        };
        // The shift between the frames is a metre or so and changes by
        // millimetres across a row, so work it out at the ends and
        // interpolate between them.
        let ends = [west, east].map(|lon| wgs84_to_nad83(Geodetic::from_degrees(lat, lon, 0.0)));
        let samples = lons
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
                let sea = self
                    .sea_level
                    .at(lat, lon)
                    .ok_or_else(|| uncovered("EGM2008 geoid model", lat, lon))?;
                let height = self
                    .heights
                    .iter()
                    .find_map(|s| s.at(nad_lat, nad_lon))
                    .map_or(f32::NAN, |height| (height + to_ellipsoid) as f32);
                Ok((height, sea as f32))
            })
            .collect::<Result<Vec<(f32, f32)>, String>>()?;
        let (mut heights, sea): (Vec<f32>, Vec<f32>) = samples.into_iter().unzip();
        let surveyed: Vec<bool> = heights.iter().map(|h| !h.is_nan()).collect();
        let mut water = vec![0.0; heights.len()];

        if heights.iter().any(|h| h.is_nan()) {
            if let Some(fallback) = &self.fallback {
                let other = fallback.row(lat, lons)?;
                for n in 0..heights.len() {
                    if heights[n].is_nan() {
                        (heights[n], water[n]) = (other.heights[n], other.water[n]);
                    }
                }
            }
        }
        Ok(Row {
            heights,
            water,
            sea,
            surveyed,
        })
    }
}
