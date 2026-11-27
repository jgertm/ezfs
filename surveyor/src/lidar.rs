//! Lidar returns near a line on the earth, read from LAS or LAZ files
//! into WGS 84.

use std::path::{Path, PathBuf};

use geodesy::Geodetic;
use source::{Bounds, Source};

use crate::datum::{self, Nad83, SurveyCrs};

/// The classes of returns the measuring uses, from the standard ones of
/// LAS 1.4 point formats 6 to 10: "LAS Specification 1.4 - R15", ASPRS,
/// 2019, table 17. Classes from 64 up are each survey's own.
pub mod class {
    pub const GROUND: u8 = 2;
    pub const BUILDING: u8 = 6;
    pub const LOW_NOISE: u8 = 7;
    pub const WATER: u8 = 9;
    pub const BRIDGE_DECK: u8 = 17;
    pub const HIGH_NOISE: u8 = 18;
}

/// One return, where it is in WGS 84.
#[derive(Clone, Copy, Debug)]
pub struct Return {
    /// Radians.
    pub lat: f64,
    pub lon: f64,
    /// Above the WGS 84 ellipsoid, m.
    pub height: f64,
    pub class: u8,
    /// How strongly the pulse came back, as the file has it: a number
    /// with no unit, comparable within one survey only.
    pub intensity: u16,
}

pub struct Survey {
    /// The coordinate system its files name.
    pub crs: String,
    pub adjustment: Nad83,
    pub returns: Vec<Return>,
}

/// The coordinate system a file says it is in: the WKT record of its
/// header, which LAS 1.4 requires for point formats 6 and up.
fn crs(path: &Path, header: &las::Header) -> Result<(SurveyCrs, String), String> {
    let wkt = header
        .all_vlrs()
        .find(|vlr| vlr.user_id.trim_end_matches('\0') == "LASF_Projection" && vlr.record_id == 2112)
        .ok_or(format!("{}: no coordinate system", path.display()))?;
    let wkt = String::from_utf8_lossy(&wkt.data);
    datum::parse_wkt(wkt.trim_end_matches('\0')).map_err(|e| format!("{}: {e}", path.display()))
}

/// The squared distance from a point to a line of straight pieces, in a plane.
fn distance_squared(line: &[(f64, f64)], x: f64, y: f64) -> f64 {
    line.windows(2)
        .map(|w| {
            let (ax, ay, bx, by) = (w[0].0, w[0].1, w[1].0, w[1].1);
            let (dx, dy) = (bx - ax, by - ay);
            let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            (x - ax - t * dx).powi(2) + (y - ay - t * dy).powi(2)
        })
        .fold(f64::INFINITY, f64::min)
}

/// A line with the points closer than `spacing` to the one kept before
/// them left out, the last one always kept.
fn thin(line: &[(f64, f64)], spacing: f64) -> Vec<(f64, f64)> {
    let mut kept: Vec<(f64, f64)> = Vec::new();
    for (n, &(x, y)) in line.iter().enumerate() {
        let far = kept.last().is_none_or(|&(px, py)| (x - px).hypot(y - py) >= spacing);
        if far || n + 1 == line.len() {
            kept.push((x, y));
        }
    }
    kept
}

/// The returns of one file within `reach` metres of `line`.
fn read(path: &Path, line: &[Geodetic], reach: f64, geoid18: &Source) -> Result<(String, Nad83, Vec<Return>), String> {
    let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let mut reader = las::Reader::from_path(path).map_err(|e| describe(&e))?;
    let (crs, name) = crs(path, reader.header())?;

    // The line in the file's own grid, to turn most returns away
    // before any conversion. A grid distance is a ground distance to a
    // part in a thousand anywhere in a zone, hence the margin.
    let grid: Vec<(f64, f64)> = line
        .iter()
        .map(|&g| {
            let nad = geodesy::wgs84_to_nad83(g);
            crs.projection.forward(nad.lat, nad.lon)
        })
        .collect();
    // Pieces of 40 m are enough for that: a road bends away from such
    // a chord by a fraction of a metre.
    let grid = thin(&grid, 40.0);
    let reach = reach * 1.01 + 2.0;
    let (west, east, south, north) = grid.iter().fold(
        (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY),
        |(w, e, s, n), &(x, y)| (w.min(x - reach), e.max(x + reach), s.min(y - reach), n.max(y + reach)),
    );
    let bounds = reader.header().bounds();
    if bounds.min.x > east || bounds.max.x < west || bounds.min.y > north || bounds.max.y < south {
        return Ok((name, crs.adjustment, Vec::new()));
    }

    let mut returns = Vec::new();
    loop {
        let points = reader.read_points(1 << 20).map_err(|e| describe(&e))?;
        if points.is_empty() {
            break;
        }
        for ((((x, y), z), class), intensity) in points.x().zip(points.y()).zip(points.z()).zip(points.classification()).zip(points.intensity()) {
            if x < west || x > east || y < south || y > north || distance_squared(&grid, x, y) > reach * reach {
                continue;
            }
            let (lat, lon) = crs.projection.inverse(x, y);
            // NAVD 88 to the height above NAD 83's ellipsoid, by the
            // geoid model NOAA made these NAVD 88 heights with.
            let geoid = geoid18
                .at(lat.to_degrees(), lon.to_degrees())
                .ok_or_else(|| describe(&format!("GEOID18 does not cover {}, {}", lat.to_degrees(), lon.to_degrees())))?;
            let wgs = geodesy::nad83_to_wgs84(Geodetic { lat, lon, height: z + geoid });
            returns.push(Return {
                lat: wgs.lat,
                lon: wgs.lon,
                height: wgs.height,
                class,
                intensity,
            });
        }
    }
    Ok((name, crs.adjustment, returns))
}

/// The returns of a survey's files within `reach` metres of `line`, a
/// line of WGS 84 positions close enough together to be straight
/// between. Every file must be in the same coordinate system.
pub fn near(paths: &[PathBuf], line: &[Geodetic], reach: f64, geoid18: &Path) -> Result<Survey, String> {
    let (south, north) = line.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(s, n), g| {
        (s.min(g.lat.to_degrees()), n.max(g.lat.to_degrees()))
    });
    let (west, east) = line.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(w, e), g| {
        (w.min(g.lon.to_degrees()), e.max(g.lon.to_degrees()))
    });
    let bounds = Bounds { south, west, north, east }.grown(0.1);
    let geoid18 = &source::load(geoid18, bounds)?.ok_or(format!("{}: does not reach the survey", geoid18.display()))?;

    // A file is a few seconds of decompression: one thread each.
    let files: Vec<Result<_, String>> = std::thread::scope(|scope| {
        let threads: Vec<_> = paths
            .iter()
            .map(|path| scope.spawn(move || read(path, line, reach, geoid18)))
            .collect();
        threads.into_iter().map(|t| t.join().expect("a reader panicked")).collect()
    });
    let mut survey: Option<Survey> = None;
    for (file, path) in files.into_iter().zip(paths) {
        let (crs, adjustment, mut returns) = file?;
        match &mut survey {
            None => survey = Some(Survey { crs, adjustment, returns }),
            Some(survey) if survey.crs == crs => survey.returns.append(&mut returns),
            Some(survey) => return Err(format!("{}: in {crs}, the others in {}", path.display(), survey.crs)),
        }
    }
    survey.ok_or("no lidar files".to_string())
}

/// The returns of a survey's files over a rectangle of a plan, from
/// `(west, south)` to `(east, north)`, m.
pub fn within(paths: &[PathBuf], plan: &landmark::plan::Plan, [west, south, east, north]: [f64; 4], geoid18: &Path) -> Result<Survey, String> {
    // Lines from west to east, close enough together that everything in
    // the rectangle is within reach of one.
    let spacing = 100.0;
    let rows = ((north - south) / spacing).ceil().max(1.0) as usize;
    let step = (north - south) / rows as f64;
    let line: Vec<Geodetic> = (0..rows)
        .flat_map(|row| {
            let y = south + (row as f64 + 0.5) * step;
            // Back and forth, so that the line has no long diagonals.
            let ends = if row % 2 == 0 { [west, east] } else { [east, west] };
            let columns = ((east - west) / 30.0).ceil() as usize;
            (0..=columns).map(move |c| (ends[0] + (ends[1] - ends[0]) * c as f64 / columns as f64, y))
        })
        .map(|(x, y)| geodesy::from_ecef(plan.on_ellipsoid(glam::DVec2::new(x, y), 0.0)))
        .collect();
    let mut survey = near(paths, &line, step / 2.0 + 1.0, geoid18)?;
    survey.returns.retain(|r| {
        let p = plan.of(geodesy::to_ecef(Geodetic { lat: r.lat, lon: r.lon, height: r.height }));
        (west..=east).contains(&p.x) && (south..=north).contains(&p.y)
    });
    Ok(survey)
}

/// The returns of one class in a survey's files, every one of them in
/// `region`, and the part of the earth each file covers: south, west,
/// north and east, degrees. Every file must be in the same coordinate
/// system.
pub fn of_class(paths: &[PathBuf], class: u8, geoid18: &Path, region: Bounds) -> Result<(Survey, Vec<Bounds>), String> {
    let geoid18 = &source::load(geoid18, region.grown(0.1))?.ok_or(format!("{}: does not reach the region", geoid18.display()))?;
    let read = |path: &Path| -> Result<(String, Nad83, Vec<Return>, Bounds), String> {
        let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let mut reader = las::Reader::from_path(path).map_err(|e| describe(&e))?;
        let (crs, name) = crs(path, reader.header())?;
        let b = reader.header().bounds();
        let corners = [(b.min.x, b.min.y), (b.max.x, b.min.y), (b.min.x, b.max.y), (b.max.x, b.max.y)].map(|(x, y)| {
            let (lat, lon) = crs.projection.inverse(x, y);
            (lat.to_degrees(), lon.to_degrees())
        });
        let covers = Bounds {
            south: corners.iter().map(|c| c.0).fold(f64::INFINITY, f64::min),
            west: corners.iter().map(|c| c.1).fold(f64::INFINITY, f64::min),
            north: corners.iter().map(|c| c.0).fold(f64::NEG_INFINITY, f64::max),
            east: corners.iter().map(|c| c.1).fold(f64::NEG_INFINITY, f64::max),
        };
        let mut returns = Vec::new();
        loop {
            let points = reader.read_points(1 << 20).map_err(|e| describe(&e))?;
            if points.is_empty() {
                break;
            }
            for ((((x, y), z), c), intensity) in points.x().zip(points.y()).zip(points.z()).zip(points.classification()).zip(points.intensity()) {
                if c != class {
                    continue;
                }
                let (lat, lon) = crs.projection.inverse(x, y);
                let (lat_d, lon_d) = (lat.to_degrees(), lon.to_degrees());
                if lat_d < region.south || lat_d > region.north || lon_d < region.west || lon_d > region.east {
                    continue;
                }
                let geoid = geoid18.at(lat_d, lon_d).ok_or_else(|| describe(&format!("GEOID18 does not cover {lat_d}, {lon_d}")))?;
                let wgs = geodesy::nad83_to_wgs84(Geodetic { lat, lon, height: z + geoid });
                returns.push(Return { lat: wgs.lat, lon: wgs.lon, height: wgs.height, class: c, intensity });
            }
        }
        Ok((name, crs.adjustment, returns, covers))
    };
    let files: Vec<Result<_, String>> = std::thread::scope(|scope| {
        let threads: Vec<_> = paths.iter().map(|path| scope.spawn(move || read(path))).collect();
        threads.into_iter().map(|t| t.join().expect("a reader panicked")).collect()
    });
    let mut survey: Option<Survey> = None;
    let mut covered = Vec::new();
    for (file, path) in files.into_iter().zip(paths) {
        let (crs, adjustment, mut returns, covers) = file?;
        covered.push(covers);
        match &mut survey {
            None => survey = Some(Survey { crs, adjustment, returns }),
            Some(survey) if survey.crs == crs => survey.returns.append(&mut returns),
            Some(survey) => return Err(format!("{}: in {crs}, the others in {}", path.display(), survey.crs)),
        }
    }
    Ok((survey.ok_or("no lidar files".to_string())?, covered))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_is_to_the_nearest_piece() {
        let line = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)];
        assert_eq!(distance_squared(&line, 5.0, 3.0), 9.0);
        assert_eq!(distance_squared(&line, 12.0, 5.0), 4.0);
        assert_eq!(distance_squared(&line, -3.0, -4.0), 25.0);
        let dense: Vec<(f64, f64)> = (0..=100).map(|n| (n as f64, 0.0)).collect();
        assert_eq!(thin(&dense, 40.0), [(0.0, 0.0), (40.0, 0.0), (80.0, 0.0), (100.0, 0.0)]);
    }
}
