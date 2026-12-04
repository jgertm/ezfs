//! How far the wind has blown over water to reach each point around the
//! camera: the fetch, which sets how young and short the waves are
//! (render/src/waves.rs). San Francisco Bay's waves grow over 5 to 20 km
//! of water; the open Pacific's over thousands.
//!
//! Worked out on the coarse level of the heightfield, 480 m apart, from
//! the tiles' water: a point on land has none; a point on water has the
//! fetch of the point twice a spacing upwind, plus that distance. Points
//! whose upwind neighbour is outside the level march on upwind over the
//! loaded tiles, in steps that grow with the distance, until land or
//! `LIMIT`. The wind is the same everywhere in each place's own north
//! and east, as the weather has it, and blows straight over the level.

use glam::DVec3;
use render::{HEIGHTFIELD_SIZE, HEIGHTFIELD_SPACING};
use sim::geodesy;
use terrain::Tiles;

/// The longest fetch counted, m. A wind of 10 m/s raises a fully
/// developed sea within it to 1% (Elfouhaily et al. 1997, eq. 37); a
/// gale's sea is counted a little younger than it would be.
pub const LIMIT: f64 = 2.0e6;

/// Whether the tiles have water at a point, ECEF.
pub fn wet(tiles: &Tiles, p: DVec3) -> bool {
    let g = geodesy::from_ecef(p);
    tiles.water(g.lat.to_degrees(), g.lon.to_degrees()).unwrap_or(0.0) >= 0.5
}

/// The fetch from `start` (ECEF, on the ellipsoid), marching upwind over
/// the tiles: `towards` is the way the wind blows, north and east parts
/// of a unit vector.
fn march(tiles: &Tiles, start: DVec3, towards: [f64; 2]) -> f64 {
    let mut p = start;
    let mut gone = 0.0;
    while gone < LIMIT {
        let step = (0.05 * gone).max(2.0 * HEIGHTFIELD_SPACING[1]);
        let g = geodesy::from_ecef(p);
        let frame = geodesy::ned_frame(g.lat, g.lon);
        let back = -(frame * DVec3::new(towards[0], towards[1], 0.0));
        let next = geodesy::from_ecef(p + back * step);
        p = geodesy::to_ecef(geodesy::Geodetic { height: 0.0, ..next });
        gone += step;
        if !wet(tiles, p) {
            return gone;
        }
    }
    LIMIT
}

/// The fetch at each point of the coarse level, m, row by row from the
/// south, each from the west, as `render::Heightfield` holds them;
/// `position(i, j)` is the point of column i, row j.
pub fn build(tiles: &Tiles, wind: DVec3, position: impl Fn(usize, usize) -> DVec3) -> Vec<f32> {
    build_with_water(tiles, wind, &position, |i, j| wet(tiles, position(i, j)))
}

/// As `build`, with water already sampled at exactly the same positions.
/// Only the initial water mask is shared; boundary marches still query tiles.
pub fn build_with_water(tiles: &Tiles, wind: DVec3, position: impl Fn(usize, usize) -> DVec3, water: impl Fn(usize, usize) -> bool) -> Vec<f32> {
    let n = HEIGHTFIELD_SIZE;
    let speed = wind.truncate().length();
    if speed < 1e-6 {
        return vec![LIMIT as f32; n * n];
    }
    // North and east, as the weather has the wind.
    let towards = [wind.x / speed, wind.y / speed];
    // On the level's axes, east (columns) and north (rows).
    let (ue, un) = (towards[1], towards[0]);
    let spacing = HEIGHTFIELD_SPACING[1];
    let mut fetch = vec![0.0f64; n * n];
    // A contributing neighbour lies in an earlier row or earlier in
    // this row when both axes are traversed in the wind direction.
    for cell in 0..n * n {
        let (col, row) = (cell % n, cell / n);
        let i = if ue < 0.0 { n - 1 - col } else { col };
        let j = if un < 0.0 { n - 1 - row } else { row };
        if !water(i, j) {
            continue;
        }
        let k = j * n + i;
        let (i, j) = (i as f64, j as f64);
        // Two spacings upwind: its four neighbours are all upwind of this
        // point, and done.
        let (x, y) = (i - 2.0 * ue, j - 2.0 * un);
        fetch[k] = if x < 0.0 || y < 0.0 || x > (n - 1) as f64 || y > (n - 1) as f64 {
            march(tiles, position(k % n, k / n), towards)
        } else {
            let (x0, y0) = (x.floor() as usize, y.floor() as usize);
            let (x1, y1) = ((x0 + 1).min(n - 1), (y0 + 1).min(n - 1));
            let (fx, fy) = (x - x0 as f64, y - y0 as f64);
            let at = |a: usize, b: usize| fetch[b * n + a];
            let upwind = (at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx) * (1.0 - fy) + (at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx) * fy;
            (upwind + 2.0 * spacing).min(LIMIT)
        };
    }
    fetch.into_iter().map(|f| f as f32).collect()
}
