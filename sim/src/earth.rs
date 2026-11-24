//! The surfaces of the earth the simulation flies over.

/// A height above the ellipsoid at every latitude and longitude (rad), m.
pub type Surface<'a> = &'a dyn Fn(f64, f64) -> f64;

/// The ground and the sea, both as heights above the WGS 84 ellipsoid.
///
/// The two are separate because sea level is not the ellipsoid: it is the
/// geoid, which lies up to a hundred metres above or below it. Positions
/// and terrain are geometric, relative to the ellipsoid. Altitude, as a
/// pilot and the atmosphere mean it, is relative to sea level.
#[derive(Clone, Copy)]
pub struct Earth<'a> {
    /// The solid surface: terrain, or the sea bed's lid of water.
    pub ground: Surface<'a>,
    /// Mean sea level: the geoid.
    pub sea_level: Surface<'a>,
    /// How much warmer than the standard atmosphere the air is, at every
    /// height, K. See `atmosphere`.
    pub temperature_offset: f64,
}

/// The ellipsoid itself, for a surface with nothing on it.
pub fn ellipsoid(_lat: f64, _lon: f64) -> f64 {
    0.0
}

impl Earth<'static> {
    /// An earth with no terrain whose sea level is the ellipsoid.
    pub const SMOOTH: Earth<'static> = Earth {
        ground: &ellipsoid,
        sea_level: &ellipsoid,
        temperature_offset: 0.0,
    };
}
