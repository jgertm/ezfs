//! USGS's point clouds (`@usgs_ept`), held to NOAA's survey of the same
//! streets: read as NAD 83(2011) laid on Web Mercator
//! (`datum::parse_geotiff`), their buildings' returns must fall where
//! NOAA's do, whose files name their coordinate system and are read
//! exactly. Over West Oakland, where NOAA's survey of 2025 and the
//! county's of 2021 both reach.

#[path = "src/datum.rs"]
#[allow(dead_code)]
mod datum;
#[path = "src/lidar.rs"]
#[allow(dead_code)]
mod lidar;

use std::path::PathBuf;

use source::Bounds;

fn files(variable: &str) -> Vec<PathBuf> {
    std::env::var(variable).unwrap_or_else(|_| panic!("{variable}")).split(' ').map(PathBuf::from).collect()
}

/// Metres east and north of a point, at the box's south-west corner.
fn plane(origin: (f64, f64), lat: f64, lon: f64) -> (f64, f64) {
    let a = 6_378_137.0;
    ((lon - origin.1) * a * origin.0.cos(), (lat - origin.0) * a)
}

#[test]
fn usgs_point_clouds_fall_where_noaa_s_do() {
    let region = Bounds { south: 37.7955, west: -122.2865, north: 37.8000, east: -122.2805 };
    let geoid18 = PathBuf::from(std::env::var("GEOID18").unwrap());
    let read = |paths: &[PathBuf]| {
        lidar::sparse(paths, &[lidar::class::BUILDING], &geoid18, region, &|_| true, 0.5).unwrap().0.returns
    };
    let (usgs, noaa) = (read(&files("USGS")), read(&files("NOAA")));
    let origin = (region.south.to_radians(), region.west.to_radians());
    // NOAA's roofs on a grid of half-metre cells.
    const CELL: f64 = 0.5;
    let (w, h) = (1200usize, 1200usize);
    let mut roof = vec![false; w * h];
    for r in &noaa {
        let (x, y) = plane(origin, r.lat, r.lon);
        let (c, k) = ((x / CELL).floor(), (y / CELL).floor());
        if c >= 0.0 && k >= 0.0 && (c as usize) < w && (k as usize) < h {
            roof[k as usize * w + c as usize] = true;
        }
    }
    // The share of USGS's building returns on one of NOAA's roofs,
    // moved by a quarter of a metre at a time up to three either way.
    let usgs: Vec<(f64, f64)> = usgs.iter().map(|r| plane(origin, r.lat, r.lon)).collect();
    let on = |dx: f64, dy: f64| {
        let hit = usgs
            .iter()
            .filter(|&&(x, y)| {
                let (c, k) = (((x + dx) / CELL).floor(), ((y + dy) / CELL).floor());
                c >= 0.0 && k >= 0.0 && (c as usize) < w && (k as usize) < h && roof[k as usize * w + c as usize]
            })
            .count();
        hit as f64 / usgs.len() as f64
    };
    let steps: Vec<f64> = (-12..=12).map(|n| n as f64 * 0.25).collect();
    let (best, dx, dy) = steps
        .iter()
        .flat_map(|&dx| steps.iter().map(move |&dy| (dx, dy)))
        .map(|(dx, dy)| (on(dx, dy), dx, dy))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap();
    let at_rest = on(0.0, 0.0);
    // Read as WGS 84 already, which the files' names say they are, the
    // returns would be where NAD 83(2011) to WGS 84 had not moved them:
    // back by that shift.
    let middle = geodesy::Geodetic::from_degrees((region.south + region.north) / 2.0, (region.west + region.east) / 2.0, 0.0);
    let moved = geodesy::nad83_to_wgs84(middle);
    let (ex, ny) = plane(origin, moved.lat, moved.lon);
    let (mx, my) = plane(origin, middle.lat, middle.lon);
    let (sx, sy) = (ex - mx, ny - my);
    let as_wgs84 = on(-sx, -sy);
    eprintln!("NAD 83(2011) to WGS 84 here: {sx:.2} m east, {sy:.2} m north; read as WGS 84, {as_wgs84:.3} on NOAA's roofs");
    eprintln!(
        "{} of USGS's building returns and {} of NOAA's; on NOAA's roofs as read {:.3}, at best {best:.3} moved {dx} m east and {dy} m north",
        usgs.len(),
        noaa.len(),
        at_rest
    );
    assert!(usgs.len() > 5_000 && noaa.len() > 50_000);
    assert!(dx.abs() <= 0.5 && dy.abs() <= 0.5, "USGS's returns fall {dx} m east and {dy} m north of NOAA's");
    assert!(at_rest > as_wgs84, "read as WGS 84 they fit NOAA's better: {as_wgs84} against {at_rest}");
}
