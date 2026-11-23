//! Draws the world with wgpu: sky and ground in one full-screen pass, then
//! the aircraft. Knows nothing about the simulation; the caller describes
//! each frame with a `View`.
//!
//! Positions and directions are in earth-centred (ECEF) axes. Positions
//! are absolute and in f64; everything sent to the GPU is relative to the
//! camera. The aircraft's own axes are x right, y up, z back.

mod gpu;
mod mesh;

use glam::{DVec2, DVec3, Quat, Vec3};

pub use gpu::Renderer;

/// WGSL sources. `common` is prepended to the other two.
#[derive(Clone, Debug)]
pub struct Shaders {
    pub common: String,
    pub world: String,
    pub aircraft: String,
}

/// An axis-aligned box in aircraft body space. The aircraft is drawn, and
/// casts its shadow, as a set of these.
#[derive(Clone, Copy, Debug)]
pub struct Cuboid {
    pub center: Vec3,
    pub half: Vec3,
    pub color: Vec3,
}

/// Everything that changes from frame to frame.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub camera_pos: DVec3,
    pub camera_rot: Quat,
    /// Vertical field of view, rad.
    pub fov_y: f32,
    pub aircraft_pos: DVec3,
    pub aircraft_rot: Quat,
    /// Unit vector pointing at the sun.
    pub sun_dir: Vec3,
    pub ground: Ground,
}

/// The ground under the camera: a sphere fitted to the earth there, and
/// what is drawn on it.
#[derive(Clone, Copy, Debug)]
pub struct Ground {
    /// Which way is up at the camera.
    pub up: Vec3,
    /// Camera height above the ground, m.
    pub height: f64,
    /// Radius of the sphere, m.
    pub radius: f64,
    /// Fixed, level axes that ground patterns are laid out along, and the
    /// camera's position along them (east, north) from their origin, m.
    pub east: Vec3,
    pub north: Vec3,
    pub camera: DVec2,
    pub runway: Runway,
}

/// A runway centred on the pattern origin.
#[derive(Clone, Copy, Debug)]
pub struct Runway {
    /// True heading, rad.
    pub heading: f64,
    pub length: f64,
    pub width: f64,
}
