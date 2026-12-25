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

pub mod apron;
pub mod colour;
pub mod fixture;

use glam::{DVec3, Vec3};

pub use colour::Colour;
pub use fixture::{Modes, Photometry, Toward};
pub use light_records::{Fixture, Flash, FORMAT, Light, Set, Side, ground_axes, phase};

/// A direction, ECEF, in axes along, left and up.
pub fn toward(direction: DVec3, axes: [DVec3; 3]) -> Toward {
    let d = direction.normalize_or_zero();
    Toward { axis: d.dot(axes[0]), left: d.dot(axes[1]), up: d.dot(axes[2]) }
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

/// Whether a fixture sends nothing while its control has it in its
/// day's mode: `seen` then gives nothing a renderer draws by day
/// (`Photometry::intensity`, `Photometry::mean`). A light that is always
/// on is in no day's mode.
pub fn dark_by_day(fixture: &Fixture) -> bool {
    match fixture {
        Fixture::RunwayEdge { .. }
        | Fixture::Threshold
        | Fixture::TaxiwayEdge
        | Fixture::HeliportPerimeter
        | Fixture::Reil
        | Fixture::Beacon
        | Fixture::MemorialAirway
        | Fixture::Dcb24 { .. }
        | Fixture::L810
        | Fixture::L810Flashing
        | Fixture::L864
        | Fixture::TurbineL864 { .. }
        | Fixture::Roadway { .. }
        | Fixture::Floodlight { .. }
        | Fixture::ZonalRoadway { .. }
        | Fixture::Channel { .. } => true,
        Fixture::Papi { .. } | Fixture::L865 | Fixture::L864L865 | Fixture::L856 | Fixture::L856L864 | Fixture::Position { .. } | Fixture::Anticollision { .. } | Fixture::Beam { .. } => false,
    }
}

/// What a light at `position` (ECEF) in `axes` sends towards `eye` at
/// `utc`, if anything: `None` for a light that sends nothing that way in
/// any mode.
pub fn seen(fixture: &Fixture, position: DVec3, axes: [DVec3; 3], phase: f32, eye: DVec3, utc: f64) -> Option<Seen> {
    let to_eye = eye - position;
    let toward = toward(to_eye, axes);
    let modes = fixture.intensity(toward, utc, phase as f64);
    let mean = if fixture::flashing(fixture) { fixture.mean(toward) } else { modes };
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
