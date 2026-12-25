//! Lidar returns near a line on the earth, read from LAS or LAZ files
//! into WGS 84.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use geodesy::Geodetic;
use glam::DVec2;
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
    /// The pulse had just one return.
    pub single: bool,
}

impl Return {
    pub fn geodetic(&self) -> Geodetic {
        Geodetic { lat: self.lat, lon: self.lon, height: self.height }
    }
}

/// The value that a fraction of the measures are below: the measure
/// nearest to that rank. Puts the measures in another order.
pub fn quantile(measures: &mut [f64], fraction: f64) -> Option<f64> {
    let rank = (measures.len().checked_sub(1)? as f64 * fraction).round() as usize;
    Some(*measures.select_nth_unstable_by(rank, f64::total_cmp).1)
}

/// The least and the greatest of the measures.
pub fn range(measures: impl IntoIterator<Item = f64>) -> (f64, f64) {
    measures.into_iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(x), hi.max(x)))
}

/// The least and the greatest corner of the box around the points.
pub fn extent(points: impl IntoIterator<Item = DVec2>) -> (DVec2, DVec2) {
    points
        .into_iter()
        .fold((DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)), |(lo, hi), p| (lo.min(p), hi.max(p)))
}

/// The points in groups that stand apart: those of square cells, `cell` m
/// wide, that touch along a side or at a corner. `at` gives a point's place
/// in plan.
pub fn clusters<T>(points: impl IntoIterator<Item = T>, cell: f64, at: impl Fn(&T) -> DVec2) -> Vec<Vec<T>> {
    let mut cells = BTreeMap::<(i32, i32), Vec<T>>::new();
    for p in points {
        let c = (at(&p) / cell).floor();
        cells.entry((c.x as i32, c.y as i32)).or_default().push(p);
    }
    let mut groups = Vec::new();
    while let Some((&seed, _)) = cells.first_key_value() {
        let mut group = Vec::new();
        let mut stack = vec![seed];
        while let Some((x, y)) = stack.pop() {
            let Some(points) = cells.remove(&(x, y)) else { continue };
            group.extend(points);
            stack.extend((x - 1..=x + 1).flat_map(|u| (y - 1..=y + 1).map(move |v| (u, v))));
        }
        groups.push(group);
    }
    groups
}

pub struct Survey<T = Return> {
    /// The coordinate system its files name.
    pub crs: String,
    pub adjustment: Nad83,
    pub returns: Vec<T>,
}

/// The coordinate system a file says it is in: the WKT record of its
/// header, which LAS 1.4 requires for point formats 6 and up.
/// Without WKT, the GeoTIFF names of a LAS 1.2 file, as USGS's point
/// clouds carry (`datum::parse_geotiff`).
fn crs(path: &Path, header: &las::Header) -> Result<(SurveyCrs, String), String> {
    let record = |id: u16| header.all_vlrs().find(|vlr| vlr.user_id.trim_end_matches('\0') == "LASF_Projection" && vlr.record_id == id);
    let Some(wkt) = record(2112) else {
        let ascii = record(34737).ok_or(format!("{}: no coordinate system", path.display()))?;
        return datum::parse_geotiff(&String::from_utf8_lossy(&ascii.data)).map_err(|e| format!("{}: {e}", path.display()));
    };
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

/// The returns of one file within `reach` metres of `line`; or, without
/// `strip`, in the box that holds everything that is, for a line that
/// goes to and fro over an area, where measuring to each of its pieces
/// turns nothing away.
///
/// Of a COPC file only the chunks whose boxes come within reach of the
/// line are read (`taken`): a road is a strip across a tile of a few
/// square kilometres, and reading the whole of each tile was most of a
/// measurement's time.
///
/// Each return is given to `locate`, and what it makes of it kept: a
/// measurement that files returns by place keeps no more than it needs.
fn read<T: Send>(path: &Path, line: &[Geodetic], reach: f64, strip: bool, geoid18: &Source, locate: &(impl Fn(Return) -> Option<T> + Sync)) -> Result<(String, Nad83, Vec<T>), String> {
    let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let header = las::Reader::from_path(path).map_err(|e| describe(&e))?.header().clone();
    let (crs, name) = crs(path, &header)?;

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
    let bounds = header.bounds();
    if bounds.min.x > east || bounds.max.x < west || bounds.min.y > north || bounds.max.y < south {
        return Ok((name, crs.adjustment, Vec::new()));
    }

    // The returns of some points that are within reach, added to `returns`.
    let (grid, crs_ref) = (&grid, &crs);
    let take = |points: &las::PointData, returns: &mut Vec<T>| -> Result<(), String> {
        for (((((x, y), z), class), intensity), count) in points.x().zip(points.y()).zip(points.z()).zip(points.classification()).zip(points.intensity()).zip(points.number_of_returns()) {
            if x < west || x > east || y < south || y > north || (strip && distance_squared(grid, x, y) > reach * reach) {
                continue;
            }
            let (lat, lon) = crs_ref.projection.inverse(x, y);
            // NAVD 88 to the height above NAD 83's ellipsoid, by the
            // geoid model NOAA made these NAVD 88 heights with.
            let geoid = geoid18
                .at(lat.to_degrees(), lon.to_degrees())
                .ok_or_else(|| describe(&format!("GEOID18 does not cover {}, {}", lat.to_degrees(), lon.to_degrees())))?;
            let wgs = geodesy::nad83_to_wgs84(Geodetic { lat, lon, height: z + geoid });
            returns.extend(locate(Return {
                lat: wgs.lat,
                lon: wgs.lon,
                height: wgs.height,
                class,
                intensity,
                single: count == 1,
            }));
        }
        Ok(())
    };

    // The chunks with a point that could be within reach: those whose
    // box is no further from the line than the reach, reckoned from
    // the box's middle with half its diagonal to spare.
    let near = |b: &las::Bounds| {
        if b.min.x > east || b.max.x < west || b.min.y > north || b.max.y < south {
            return false;
        }
        let spare = (b.max.x - b.min.x).hypot(b.max.y - b.min.y) / 2.0;
        distance_squared(grid, (b.min.x + b.max.x) / 2.0, (b.min.y + b.max.y) / 2.0) <= (reach + spare).powi(2)
    };
    Ok((name, crs.adjustment, taken(path, &header, &near, &take, None)?))
}

/// What `take` adds for the points of a file, in the file's order.
///
/// A COPC file is an octree of chunks, each compressed by itself: only
/// the chunks whose boxes `wanted` passes are read, on the tool's
/// threads (`laps::parallel`), one at a time, chunks being of very
/// different sizes; each chunk's returns are kept by themselves
/// and put together in the order the chunks are in the file, which is
/// the order reading the whole file gives them in. Any other LAS or
/// LAZ file is read whole, on one thread.
///
/// With `spacing`, only a COPC file's levels whose points are at least
/// that far apart, m, are read: the coarser levels hold a thinner but
/// even sample of the whole (the COPC specification, "spacing", halved
/// at each level), for a measurement that needs no more.
fn taken<T: Send>(
    path: &Path,
    header: &las::Header,
    wanted: &(dyn Fn(&las::Bounds) -> bool + Sync),
    take: &(dyn Fn(&las::PointData, &mut Vec<T>) -> Result<(), String> + Sync),
    spacing: Option<f64>,
) -> Result<Vec<T>, String> {
    let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let Some(info) = header.copc_info_vlr() else {
        // A file far from what is wanted is not read at all, as a COPC
        // file's chunks are not: each block of the regional buildings
        // is given every node of USGS's point clouds.
        if !wanted(&header.bounds()) {
            return Ok(Vec::new());
        }
        let mut reader = las::Reader::from_path(path).map_err(|e| describe(&e))?;
        let mut returns = Vec::new();
        loop {
            let points = reader.read_points(1 << 20).map_err(|e| describe(&e))?;
            if points.is_empty() {
                break;
            }
            take(&points, &mut returns)?;
        }
        return Ok(returns);
    };
    let mut chunks: Vec<las::copc::Entry> = las::CopcReader::from_path(path)
        .map_err(|e| describe(&e))?
        .hierarchy_entries()
        .filter(|entry| entry.point_count > 0 && spacing.is_none_or(|s| info.spacing / 2f64.powi(entry.key.l) >= s) && wanted(&entry.key.bounds(&info)))
        .collect();
    chunks.sort_by_key(|entry| entry.offset);
    let read_chunk = |entry: &las::copc::Entry| -> Result<Vec<T>, String> {
        READERS.with_borrow_mut(|held| {
            // A reader a thread for each of the last few files it read
            // chunks of: a thread goes on to another file's chunks when
            // it comes free.
            let at = match held.iter().position(|(of, _)| of == path) {
                Some(at) => at,
                None => {
                    if held.len() == READERS_KEPT {
                        held.remove(0);
                    }
                    held.push((path.to_path_buf(), las::CopcReader::from_path(path).map_err(|e| describe(&e))?));
                    held.len() - 1
                }
            };
            let mut returns = Vec::new();
            take(&held[at].1.read_entry(entry).map_err(|e| describe(&e))?, &mut returns)?;
            Ok(returns)
        })
    };
    let mut returns = Vec::new();
    for chunk in laps::parallel::map_singly(&chunks, |_, entry| read_chunk(entry)) {
        returns.append(&mut chunk?);
    }
    Ok(returns)
}

thread_local! {
    /// The files a thread has read chunks of lately, and their readers.
    static READERS: std::cell::RefCell<Vec<(PathBuf, las::CopcReader<'static, std::io::BufReader<std::fs::File>>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// How many files' readers a thread keeps open.
const READERS_KEPT: usize = 4;

/// The returns of a survey's files within `reach` metres of `line`, a
/// line of WGS 84 positions close enough together to be straight
/// between. Every file must be in the same coordinate system.
pub fn near(paths: &[PathBuf], line: &[Geodetic], reach: f64, geoid18: &Path) -> Result<Survey, String> {
    about(paths, line, reach, true, geoid18, &Some)
}

/// `near`; without `strip`, every return of the box around what is
/// near; each made what `locate` makes of it.
fn about<T: Send>(paths: &[PathBuf], line: &[Geodetic], reach: f64, strip: bool, geoid18: &Path, locate: &(impl Fn(Return) -> Option<T> + Sync)) -> Result<Survey<T>, String> {
    let (south, north) = line.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(s, n), g| {
        (s.min(g.lat.to_degrees()), n.max(g.lat.to_degrees()))
    });
    let (west, east) = line.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(w, e), g| {
        (w.min(g.lon.to_degrees()), e.max(g.lon.to_degrees()))
    });
    let bounds = Bounds { south, west, north, east }.grown(0.1);
    let geoid18 = &source::load(geoid18, bounds)?.ok_or(format!("{}: does not reach the survey", geoid18.display()))?;

    // A file is a few seconds of decompression, its chunks shared out
    // over the threads with every other file's (`taken`).
    let files: Vec<Result<_, String>> = laps::parallel::map_singly(paths, |_, path| read(path, line, reach, strip, geoid18, locate));
    let mut survey: Option<Survey<T>> = None;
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
    let mut survey = covering(paths, plan, [west, south, east, north], geoid18, &Some)?;
    survey.returns.retain(|r| {
        let p = plan.of_geodetic(r.geodetic());
        (west..=east).contains(&p.x) && (south..=north).contains(&p.y)
    });
    Ok(survey)
}

/// The returns over a rectangle of a plan and some way around it, in
/// the order of the files and their chunks, each made what `locate`
/// makes of it: `locate` says which are in the rectangle.
pub fn covering<T: Send>(paths: &[PathBuf], plan: &landmark::plan::Plan, [west, south, east, north]: [f64; 4], geoid18: &Path, locate: &(impl Fn(Return) -> Option<T> + Sync)) -> Result<Survey<T>, String> {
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
    // The rectangle's own test is `locate`'s: no need to measure to
    // the line.
    about(paths, &line, step / 2.0 + 1.0, false, geoid18, locate)
}

/// The returns of one class in a survey's files, every one of them in
/// `region`, and the part of the earth each file covers: south, west,
/// north and east, degrees. Every file must be in the same coordinate
/// system.
///
/// Of a COPC file, only the chunks are read that `wanted` passes, given
/// the part of the earth a chunk's box covers and some more: the class
/// of a return is known only once its chunk is decompressed, and what
/// is nowhere near anything asked about need not be.
pub fn of_class(
    paths: &[PathBuf],
    class: u8,
    geoid18: &Path,
    region: Bounds,
    wanted: &(dyn Fn(Bounds) -> bool + Sync),
) -> Result<(Survey, Vec<Bounds>), String> {
    selected(paths, geoid18, region, wanted, &|c, _, _| c == class)
}

/// As `of_class`, selecting returns in their native projected grid before
/// transforming them. A survey can measure sparse ground and all steel in
/// the same read of each compressed chunk.
pub fn selected(
    paths: &[PathBuf],
    geoid18: &Path,
    region: Bounds,
    wanted: &(dyn Fn(Bounds) -> bool + Sync),
    accept: &(dyn Fn(u8, f64, f64) -> bool + Sync),
) -> Result<(Survey, Vec<Bounds>), String> {
    selected_to(paths, geoid18, region, wanted, accept, None)
}

/// The returns of several classes in one read of the files, as
/// `of_class`, reading only the levels of a COPC file whose points are
/// at least `spacing` apart, m (`taken`).
pub fn sparse(
    paths: &[PathBuf],
    classes: &[u8],
    geoid18: &Path,
    region: Bounds,
    wanted: &(dyn Fn(Bounds) -> bool + Sync),
    spacing: f64,
) -> Result<(Survey, Vec<Bounds>), String> {
    selected_to(paths, geoid18, region, wanted, &|c, _, _| classes.contains(&c), Some(spacing))
}

fn selected_to(
    paths: &[PathBuf],
    geoid18: &Path,
    region: Bounds,
    wanted: &(dyn Fn(Bounds) -> bool + Sync),
    accept: &(dyn Fn(u8, f64, f64) -> bool + Sync),
    spacing: Option<f64>,
) -> Result<(Survey, Vec<Bounds>), String> {
    let files = selected_tiles(paths, geoid18, region, wanted, accept, spacing)?;
    let mut survey: Option<Survey> = None;
    let mut covered = Vec::new();
    for (file, path) in files.into_iter().zip(paths) {
        let (crs, adjustment, mut returns, covers) = file;
        covered.push(covers);
        // Each file's returns are in WGS 84 already: surveys of other
        // grids go together, of one adjustment of NAD 83.
        match &mut survey {
            None => survey = Some(Survey { crs, adjustment, returns }),
            Some(survey) if survey.adjustment == adjustment => {
                if !survey.crs.split(" and ").any(|c| c == crs) {
                    survey.crs = format!("{} and {crs}", survey.crs);
                }
                survey.returns.append(&mut returns)
            }
            Some(survey) => return Err(format!("{}: in {crs}, the others in {}", path.display(), survey.crs)),
        }
    }
    Ok((survey.ok_or("no lidar files".to_string())?, covered))
}

/// Keep each tile's returns separate when a survey must attribute individual measurements.
pub fn selected_tiles(
    paths: &[PathBuf], geoid18: &Path, region: Bounds,
    wanted: &(dyn Fn(Bounds) -> bool + Sync),
    accept: &(dyn Fn(u8, f64, f64) -> bool + Sync),
    spacing: Option<f64>,
) -> Result<Vec<(String, Nad83, Vec<Return>, Bounds)>, String> {
    let geoid18 = &source::load(geoid18, region.grown(0.1))?.ok_or(format!("{}: does not reach the region", geoid18.display()))?;
    let read = |path: &Path| -> Result<(String, Nad83, Vec<Return>, Bounds), String> {
        let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let header = las::Reader::from_path(path).map_err(|e| describe(&e))?.header().clone();
        let (crs, name) = crs(path, &header)?;
        let b = header.bounds();
        // The part of the earth a box of the file's grid covers: its
        // corners', which is all of it but a sliver where a side bows.
        let crs_ref = &crs;
        let covered = |b: &las::Bounds| {
            let corners = [(b.min.x, b.min.y), (b.max.x, b.min.y), (b.min.x, b.max.y), (b.max.x, b.max.y)].map(|(x, y)| {
                let (lat, lon) = crs_ref.projection.inverse(x, y);
                (lat.to_degrees(), lon.to_degrees())
            });
            Bounds {
                south: corners.iter().map(|c| c.0).fold(f64::INFINITY, f64::min),
                west: corners.iter().map(|c| c.1).fold(f64::INFINITY, f64::min),
                north: corners.iter().map(|c| c.0).fold(f64::NEG_INFINITY, f64::max),
                east: corners.iter().map(|c| c.1).fold(f64::NEG_INFINITY, f64::max),
            }
        };
        let covers = covered(&b);
        // A chunk's box with the sliver and more to spare: a thousandth
        // of a degree, a hundred metres.
        let near = |b: &las::Bounds| {
            let c = covered(b);
            wanted(Bounds { south: c.south - 0.001, west: c.west - 0.001, north: c.north + 0.001, east: c.east + 0.001 })
        };
        // USGS's county surveys of 2021 leave their buildings
        // unassigned (class 1): ground, noise and bridge decks are
        // classed, everything else is not. Within a building's outline
        // that is its roof and what overhangs it: read as the building
        // class. `//surveyor:usgs_ept_test` found the Alameda survey's
        // returns over West Oakland of classes 1, 2, 7, 17 and 18 only.
        let unassigned_are_buildings = matches!(crs.projection, datum::Projection::WebMercator);
        let take = |points: &las::PointData, returns: &mut Vec<Return>| -> Result<(), String> {
            for (((((x, y), z), c), intensity), count) in points.x().zip(points.y()).zip(points.z()).zip(points.classification()).zip(points.intensity()).zip(points.number_of_returns()) {
                let c = if unassigned_are_buildings && c == 1 { class::BUILDING } else { c };
                if !accept(c, x, y) {
                    continue;
                }
                let (lat, lon) = crs_ref.projection.inverse(x, y);
                let (lat_d, lon_d) = (lat.to_degrees(), lon.to_degrees());
                if lat_d < region.south || lat_d > region.north || lon_d < region.west || lon_d > region.east {
                    continue;
                }
                let geoid = geoid18.at(lat_d, lon_d).ok_or_else(|| describe(&format!("GEOID18 does not cover {lat_d}, {lon_d}")))?;
                let wgs = geodesy::nad83_to_wgs84(Geodetic { lat, lon, height: z + geoid });
                returns.push(Return { lat: wgs.lat, lon: wgs.lon, height: wgs.height, class: c, intensity, single: count == 1 });
            }
            Ok(())
        };
        let returns = taken(path, &header, &near, &take, spacing)?;
        Ok((name, crs.adjustment, returns, covers))
    };
    laps::parallel::map_singly(paths, |_, path| read(path)).into_iter().collect()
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
