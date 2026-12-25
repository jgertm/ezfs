//! The heights the terrain's shadows are worked out from: the loaded
//! terrain around the camera on the renderer's grid (`render::Heightfield`).
//!
//! With it, how far the wind has blown over water to each point of the
//! coarse level (`fetch`). Made again when the camera has gone a quarter
//! of the way to the edge of the fine level, when the terrain becomes
//! complete and when the wind turns. Making it
//! asks the tiles for 131,072 heights, which takes tens of milliseconds:
//! a flight that is flown makes it over several frames (`Building`).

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
    let mut building = Building::new(around, wind);
    while !building.advance(tiles, geoid, usize::MAX) {}
    building.finish()
}

/// The work a frame of a flight gives a heightfield that is made over
/// several (`Building::advance`): heights asked of the tiles, and cells
/// of the fetch. The whole is 131,072 heights and 65,536 cells, with a
/// march for each cell of water at the level's upwind edges
/// (`fetch::MARCH_WORK`): some 50 to 60 frames, a second at 60 frames a
/// second, each with 1 to 2 ms of it on the build server.
pub const FRAME_WORK: usize = 4096;

/// A heightfield as it is made, some of it at a time. A flight makes
/// its next one over several frames and draws with the last until it is
/// done: made in one frame it took 130 ms on the bench worker, and the
/// frame was late.
pub struct Building {
    /// Where the camera was when it began, ECEF.
    pub around: DVec3,
    origin: DVec3,
    east: DVec3,
    north: DVec3,
    up: DVec3,
    radius: f64,
    pub wind: DVec3,
    heights: Vec<f32>,
    /// Whether the tiles have water at each point of the coarse level.
    water: Vec<bool>,
    fetch: crate::fetch::Building,
}

impl Building {
    pub fn new(around: DVec3, wind: DVec3) -> Building {
        let g = geodesy::from_ecef(around);
        let origin = geodesy::to_ecef(geodesy::Geodetic { height: 0.0, ..g });
        let frame = geodesy::ned_frame(g.lat, g.lon);
        let (north, east, up) = (frame * DVec3::X, frame * DVec3::Y, frame * DVec3::NEG_Z);
        let radius = (geodesy::meridian_radius(g.lat) * geodesy::normal_radius(g.lat)).sqrt();
        Building {
            around,
            origin,
            east,
            north,
            up,
            radius,
            wind,
            heights: Vec::with_capacity(2 * HEIGHTFIELD_SIZE * HEIGHTFIELD_SIZE),
            water: Vec::with_capacity(HEIGHTFIELD_SIZE * HEIGHTFIELD_SIZE),
            fetch: crate::fetch::Building::new(wind),
        }
    }

    /// Does `work` of it at most, a height or a cell of the fetch each
    /// one. Returns whether it is all done. Asked for all of it, it uses
    /// every core.
    pub fn advance(&mut self, tiles: &Tiles, geoid: &Geoid, work: usize) -> bool {
        let n = HEIGHTFIELD_SIZE;
        let moving_air = !(self.wind.truncate().length() < 1e-6);
        let (origin, east, north, up, radius) = (self.origin, self.east, self.north, self.up, self.radius);
        let sample = |k: usize| {
            let (level, i, j) = (k / (n * n), k % n, k % (n * n) / n);
            let (lat, lon) = geodesy::near_ellipsoid(Heightfield::position(origin, east, north, up, radius, level, i, j));
            let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
            let tile = tiles.finest_loaded(lat, lon);
            let height = tile.map(|tile| tile.height(lat, lon)).unwrap_or_else(|| geoid.height(lat, lon));
            let water = (level == 1 && moving_air).then(|| tile.map(|tile| tile.water(lat, lon)).unwrap_or(0.0) >= 0.5);
            (height as f32, water)
        };
        let from = self.heights.len();
        let count = (2 * n * n - from).min(work);
        let samples = if work == usize::MAX { crate::fetch::spread(count, |k| sample(from + k)) } else { (from..from + count).map(sample).collect() };
        for (height, water) in samples {
            self.heights.push(height);
            self.water.extend(water);
        }
        if self.heights.len() < 2 * n * n {
            return false;
        }
        // These are the same coarse positions, tile lookups and conversions `wet`
        // would repeat. Keep no cache across anchors, winds or terrain updates.
        let water = &self.water;
        self.fetch.advance(tiles, |i, j| Heightfield::position(origin, east, north, up, radius, 1, i, j), |i, j| water[j * n + i], if work == usize::MAX { work } else { work.saturating_sub(count).max(1) })
    }

    /// The work done so far, as `advance` counts it.
    pub fn spent(&self) -> usize {
        self.heights.len() + self.fetch.spent
    }

    /// The heightfield, all of it done.
    pub fn finish(self) -> Heightfield {
        Heightfield {
            fetch: self.fetch.finish(),
            marine: Vec::new(),
            origin: self.origin,
            east: self.east,
            north: self.north,
            up: self.up,
            radius: self.radius,
            heights: self.heights,
        }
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
    let (ground, water): (Vec<_>, Vec<_>) = crate::fetch::spread(n * n, |k| {
        let p = position(k % n, k / n);
        let g = geodesy::from_ecef(p);
        let (lat, lon) = (g.lat.to_degrees(), g.lon.to_degrees());
        let sea_level = geoid.height(lat, lon) as f32;
        (field.heights[n * n + k] - sea_level, crate::fetch::wet(tiles, p))
    })
    .into_iter()
    .unzip();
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
