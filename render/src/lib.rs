//! Draws the world with wgpu: sky and ground in one full-screen pass, then
//! the aircraft. Knows nothing about the simulation; the caller describes
//! each frame with a `View`.
//!
//! The render frame is right-handed with y up. Positions are absolute and
//! in f64; everything sent to the GPU is relative to the camera.

mod gpu;
mod mesh;

use glam::{DVec3, Quat, Vec3};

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
}
