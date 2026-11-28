//! Lights that are points: the lights of an airport, of an obstacle,
//! of a bridge and of an aircraft, as data, and what each sends towards
//! an eye. No browser and no GPU: the page works out each light's
//! intensity towards the camera here, every frame, and the renderer
//! draws it as a point of that intensity (README, "Lights").
//!
//! A light is a place, the axes it is mounted in and a `Fixture`, the
//! kind of light it is, whose photometry `fixture` has from the
//! standard it is built to. Colours are in `colour`.
//!
//! # The file
//!
//! A set of lights is JSON, `Set`: written by the build for each
//! landmark that has lights (`modeller`) and for the obstacles of a
//! region (`surveyor obstacles`), and read by the page.

pub mod colour;
pub mod fixture;

use glam::{DVec3, Vec3};
use serde::{Deserialize, Serialize};

pub use colour::Colour;
pub use fixture::{Fixture, Flash, Modes, Side, Toward};

pub const FORMAT: u32 = 1;

/// A light on the earth.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Light {
    /// What it is, in words of the standard: `runway_edge`, `papi`,
    /// `obstruction`.
    pub what: String,
    /// Where it is, ECEF, m. If `ground` is set, this is the point of
    /// the ellipsoid under it and the light stands `mount` metres above
    /// the ground there as the page draws it: an airport's lights stand
    /// on the terrain, whose height the description does not hold.
    /// Otherwise it is the light itself, in WGS 84.
    pub at: [f64; 3],
    pub ground: bool,
    pub mount: f32,
    /// Which way its axis points, degrees clockwise from true north;
    /// its axis is level.
    pub facing: f32,
    pub fixture: Fixture,
    /// How far through its cycle it is from others of its kind, 0 to 1:
    /// lights that flash together share it (`phase`).
    pub phase: f32,
}

/// The lights of a landmark or a region.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Set {
    pub format: u32,
    pub name: String,
    /// Notices that must go with anything made from this file.
    pub attribution: Vec<String>,
    /// Where each kind of light's place comes from, in words: what is
    /// measured and what is a rule.
    pub sources: Vec<String>,
    pub lights: Vec<Light>,
}

impl Set {
    pub fn from_json(json: &str) -> Result<Set, String> {
        let set: Set = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if set.format != FORMAT {
            return Err(format!("a set of lights of format {}, not {FORMAT}", set.format));
        }
        Ok(set)
    }
}

/// A light's own axes at a place on the earth: up the ellipsoid's
/// normal there, its axis level at `facing` degrees clockwise from
/// north, and left of that.
pub fn ground_axes(at: DVec3, facing: f64) -> [DVec3; 3] {
    let g = geodesy::from_ecef(at);
    let (sl, cl) = g.lat.sin_cos();
    let (so, co) = g.lon.sin_cos();
    let up = DVec3::new(cl * co, cl * so, sl);
    let east = DVec3::new(-so, co, 0.0);
    let north = up.cross(east);
    let (s, c) = facing.to_radians().sin_cos();
    let axis = north * c + east * s;
    [axis, up.cross(axis), up]
}

/// A direction, ECEF, in axes along, left and up.
pub fn toward(direction: DVec3, axes: [DVec3; 3]) -> Toward {
    let d = direction.normalize_or_zero();
    Toward { axis: d.dot(axes[0]), left: d.dot(axes[1]), up: d.dot(axes[2]) }
}

/// Where a light is in its cycle, 0 to 1, from where it is: the hash of
/// the 1 m cell of the `noise` lattice it is in, stream `LIGHT_PHASE`.
/// Lights that flash together (a runway end's REILs) take one place's.
pub fn phase(at: DVec3) -> f32 {
    let p = noise::Point::new(noise::volume(at, 1.0));
    let words = p.cell.map(|c| c as u32);
    let hash = noise::xxh32(noise::LIGHT_PHASE.key().0, &words);
    (hash >> 8) as f32 / 16_777_216.0
}

/// A light as the renderer draws it, from the camera: `render::Lamp`
/// without the renderer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    /// From the camera, m.
    pub offset: Vec3,
    pub radius: f32,
    pub modes: Modes,
    pub switch: [f32; 2],
    /// What share of its light counts for its glare in each mode, day,
    /// twilight and night: `Fixture::glare`.
    pub glare: [f32; 3],
    /// What it sends on average over its flashes, as luminous intensity,
    /// cd, in each mode: `Fixture::mean`.
    pub mean: [f32; 3],
}

/// What a light at `position` (ECEF) in `axes` sends towards `eye` at
/// `utc`, if anything: `None` for a light that sends nothing that way in
/// any mode.
pub fn seen(fixture: &Fixture, position: DVec3, axes: [DVec3; 3], phase: f32, eye: DVec3, utc: f64) -> Option<Seen> {
    let to_eye = eye - position;
    let toward = toward(to_eye, axes);
    let modes = fixture.intensity(toward, utc, phase as f64);
    let mean = fixture.mean(toward);
    let y = |c: glam::Vec3| c.dot(crate::colour::LUMINANCE);
    // Kept between its flashes too, for its mean (render's meter).
    (modes.most() > 0.0 || mean.most() > 0.0).then(|| Seen {
        offset: (-to_eye).as_vec3(),
        radius: fixture.radius(),
        modes,
        switch: fixture.switch().map(|s| s as f32),
        glare: fixture.glare(),
        mean: [y(mean.day), y(mean.twilight), y(mean.night)],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_axes_point_where_they_face() {
        let at = geodesy::to_ecef(geodesy::Geodetic::from_degrees(37.46, -122.11, 0.0));
        let [axis, left, up] = ground_axes(at, 90.0);
        let east = geodesy::to_ecef(geodesy::Geodetic::from_degrees(37.46, -122.1099, 0.0)) - at;
        assert!(axis.dot(east.normalize()) > 0.9999);
        assert!(left.dot(up.cross(axis)) > 0.9999 && axis.dot(up).abs() < 1e-12);
    }

    #[test]
    fn phase_is_a_function_of_place() {
        let at = DVec3::new(-2_700_000.0, -4_290_000.0, 3_860_000.0);
        assert_eq!(phase(at), phase(at + DVec3::splat(0.1)));
        assert_ne!(phase(at), phase(at + DVec3::X * 3.0));
        assert!((0.0..1.0).contains(&phase(at)));
    }
}
