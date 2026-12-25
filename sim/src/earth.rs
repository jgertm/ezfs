//! The surfaces of the earth the simulation flies over, and its weather.

use std::sync::Arc;

use crate::atmosphere::Weather;
use crate::solid::Solid;

/// A height above the ellipsoid at every latitude and longitude (rad), m.
pub type Surface<'a> = &'a dyn Fn(f64, f64) -> f64;

/// Whether something is so at a latitude and longitude, rad.
pub type Extent<'a> = &'a dyn Fn(f64, f64) -> bool;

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
    /// Where the ground is water, which bears no wheel and no wreck.
    pub water: Extent<'a>,
    /// Mean sea level: the geoid.
    pub sea_level: Surface<'a>,
    /// The air's departure from the standard atmosphere, and the wind.
    /// See `atmosphere`.
    pub weather: Weather,
    /// How far the marine layer reaches over the terrain. None where that is
    /// not known; it then hides nothing.
    pub marine: Option<&'a clouds::marine::MarineMap>,
    /// What an aircraft can strike: `solid`.
    pub solids: &'a [Arc<Solid>],
    /// What a camera cannot see through, nor stand in: the same, but for a
    /// flight that strikes nothing.
    pub stands: &'a [Arc<Solid>],
    /// Whether an aircraft breaks past what it bears: `structure`.
    pub loads_break: bool,
    /// The time, UTC, as `Flight::utc` counts it: the air moves then as it
    /// does then and there (`wind`). None for the weather's wind the same
    /// at every place and height, as a trim solve and the flight model's
    /// tests want it. Who steps an aircraft with it renews `State::around`
    /// each frame (`wind::Around::after`).
    pub utc: Option<f64>,
}

/// The ellipsoid itself, for a surface with nothing on it.
pub fn ellipsoid(_lat: f64, _lon: f64) -> f64 {
    0.0
}

/// No water anywhere.
pub fn dry(_lat: f64, _lon: f64) -> bool {
    false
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
        water: &dry,
        sea_level: &ellipsoid,
        weather: Weather::STANDARD,
        marine: None,
        solids: &[],
        stands: &[],
        loads_break: false,
        utc: None,
    };
}
