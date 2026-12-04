//! The heights the terrain's shadows are worked out from: the loaded
//! terrain around the camera on the renderer's grid (`render::Heightfield`).
//!
//! With it, how far the wind has blown over water to each point of the
//! coarse level (`fetch`). Made again when the camera has gone a quarter
//! of the way to the edge of the fine level, when the terrain becomes
//! complete and when the wind turns. Making it
//! asks the tiles for 131,072 heights, which takes tens of milliseconds:
//! a frame that does it is late.

#[path = "fetch_oracle.rs"]
mod fetch;

use glam::DVec3;
use render::{HEIGHTFIELD_SIZE, HEIGHTFIELD_SPACING, Heightfield};
use sim::geodesy;
use terrain::{Geoid, Tiles};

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
    for level in 0..2 {
        for j in 0..HEIGHTFIELD_SIZE {
            for i in 0..HEIGHTFIELD_SIZE {
                let p = geodesy::from_ecef(Heightfield::position(origin, east, north, up, radius, level, i, j));
                let (lat, lon) = (p.lat.to_degrees(), p.lon.to_degrees());
                let height = tiles.height(lat, lon).unwrap_or_else(|| geoid.height(lat, lon));
                heights.push(height as f32);
            }
        }
    }
    let fetch = fetch::build(tiles, wind, |i, j| Heightfield::position(origin, east, north, up, radius, 1, i, j));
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

