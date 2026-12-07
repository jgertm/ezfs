//! The heights the terrain's shadows are worked out from: the loaded
//! terrain around the camera on the renderer's grid (`render::Heightfield`).
//!
//! With it, how far the wind has blown over water to each point of the
//! coarse level (`fetch`). Made again when the camera has gone a quarter
//! of the way to the edge of the fine level, when the terrain becomes
//! complete and when the wind turns. Making it
//! asks the tiles for 131,072 heights, which takes tens of milliseconds:
//! a frame that does it is late.

use glam::DVec3;
use render::{HEIGHTFIELD_SIZE, HEIGHTFIELD_SPACING, Heightfield};
use sim::geodesy;
use terrain::{Geoid, Surface, Tiles};

/// How far the camera may move from the heightfield's origin before it
/// is made again, m.
pub const REACH: f64 = HEIGHTFIELD_SPACING[0] * HEIGHTFIELD_SIZE as f64 / 8.0;

/// The heightfield around a point (ECEF), from what the tiles hold, and
/// sea level where they hold nothing.
pub fn build(around: DVec3, tiles: &Tiles, geoid: &Geoid, wind: DVec3) -> Heightfield {
    let g = geodesy::from_ecef(around);
    let origin = geodesy::to_ecef(geodesy::Geodetic { height: 0.0, ..g });
    let frame = geodesy::ned_frame(g.lat, g.lon);
    let (north, east, up) = (frame * DVec3::X, frame * DVec3::Y, frame * DVec3::NEG_Z);
    let radius = (geodesy::meridian_radius(g.lat) * geodesy::normal_radius(g.lat)).sqrt();
    let mut heights = Vec::with_capacity(2 * HEIGHTFIELD_SIZE * HEIGHTFIELD_SIZE);
    let mut water = Vec::with_capacity(HEIGHTFIELD_SIZE * HEIGHTFIELD_SIZE);
    let moving_air = !(wind.truncate().length() < 1e-6);
    for level in 0..2 {
        for j in 0..HEIGHTFIELD_SIZE {
            for i in 0..HEIGHTFIELD_SIZE {
                let p = geodesy::from_ecef(Heightfield::position(origin, east, north, up, radius, level, i, j));
                let (lat, lon) = (p.lat.to_degrees(), p.lon.to_degrees());
                let tile = tiles.finest_loaded(lat, lon);
                let height = tile.map(|tile| tile.height(lat, lon)).unwrap_or_else(|| geoid.height(lat, lon));
                heights.push(height as f32);
                if level == 1 && moving_air {
                    water.push(tile.map(|tile| tile.water(lat, lon)).unwrap_or(0.0) >= 0.5);
                }
            }
        }
    }
    // These are the same coarse positions, tile lookups and conversions `wet`
    // would repeat. Keep no cache across anchors, winds or terrain updates.
    let fetch = crate::fetch::build_with_water(
        tiles,
        wind,
        |i, j| Heightfield::position(origin, east, north, up, radius, 1, i, j),
        |i, j| water[j * HEIGHTFIELD_SIZE + i],
    );
    Heightfield {
        fetch,
        marine: Vec::new(),
        origin,
        east,
        north,
        up,
        radius,
        heights,
    }
}

/// The direction the marine air comes in from on a calm day, degrees
/// true: the Bay Area's prevailing sea breeze, as `settings::DEFAULT_WIND`.
const SEA_BREEZE_FROM: f64 = 300.0;

/// Where the marine layer reaches over the heightfield's coarse level
/// (`clouds::marine`): its open sea is water the wind has crossed
/// `SEA_FETCH` of open water to reach, the wind of the weather or, in a
/// calm, the sea breeze. None without a marine layer.
pub fn marine(field: &Heightfield, tiles: &Tiles, geoid: &Geoid, weather: &sim::atmosphere::Weather) -> Option<clouds::marine::MarineMap> {
    let marine = weather.clouds.marine?;
    let n = HEIGHTFIELD_SIZE;
    let position = |i: usize, j: usize| Heightfield::position(field.origin, field.east, field.north, field.up, field.radius, 1, i, j);
    let mut ground = Vec::with_capacity(n * n);
    let mut water = Vec::with_capacity(n * n);
    for k in 0..n * n {
        let p = position(k % n, k / n);
        let g = geodesy::from_ecef(p);
        let (lat, lon) = (g.lat.to_degrees(), g.lon.to_degrees());
        let sea_level = geoid.height(lat, lon) as f32;
        ground.push(field.heights[n * n + k] - sea_level);
        water.push(crate::fetch::wet(tiles, p));
    }
    let wind = if weather.wind.truncate().length() > 0.5 {
        weather.wind
    } else {
        sim::atmosphere::Weather::wind_from(SEA_BREEZE_FROM.to_radians(), 1.0)
    };
    let fetch = if wind == weather.wind && field.fetch.len() == n * n { field.fetch.clone() } else { crate::fetch::build(tiles, wind, position) };
    let sea: Vec<bool> = (0..n * n).map(|k| water[k] && fetch[k] as f64 >= clouds::marine::SEA_FETCH).collect();
    let points = clouds::marine::build(n, HEIGHTFIELD_SPACING[1], &ground, &water, &sea, marine.inversion);
    Some(clouds::marine::MarineMap {
        origin: field.origin,
        east: field.east,
        north: field.north,
        size: n,
        spacing: HEIGHTFIELD_SPACING[1],
        points,
    })
}
