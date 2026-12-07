//! The surfaces of the earth the simulation flies over, and its weather.

use crate::atmosphere::Weather;
use crate::obstacle::Tube;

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
    /// The air's departure from the standard atmosphere, and the wind.
    /// See `atmosphere`.
    pub weather: Weather,
    /// Structures that crash an aircraft that touches them: `obstacle`.
    pub obstacles: &'a [Tube],
}

/// The ellipsoid itself, for a surface with nothing on it.
pub fn ellipsoid(_lat: f64, _lon: f64) -> f64 {
    0.0
}

impl Earth<'_> {
    /// The height above mean sea level, m, of a point `height` above the
    /// ellipsoid at a latitude and longitude (rad): altitude, as a pilot
    /// and the atmosphere mean it, everywhere the flight, the scene and
    /// the sky take one.
    pub fn altitude(&self, lat: f64, lon: f64, height: f64) -> f64 {
        height - (self.sea_level)(lat, lon)
    }
}

impl Earth<'static> {
    /// An earth with no terrain whose sea level is the ellipsoid.
    pub const SMOOTH: Earth<'static> = Earth {
        ground: &ellipsoid,
        sea_level: &ellipsoid,
        weather: Weather::STANDARD,
        obstacles: &[],
    };
}
