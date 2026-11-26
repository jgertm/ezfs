//! What is laid on the ground, on the GPU: sheets of pavement and paint
//! (`landmark::paint` has the format and why pavement is not a mesh;
//! `shaders/paint.wgsl` reads this).
//!
//! The sheets in the renderer are kept one after another in one buffer
//! of 32-bit words. Each frame the renderer says which of them are in
//! sight and where each one's plan is from the camera.

use bytemuck::{Pod, Zeroable};
use glam::DVec3;

/// How many sheets may be in sight at once. Mirrored in paint.wgsl.
/// With more than that in sight, the first of `View::paints` are drawn:
/// the page lists the nearest first.
pub const MAX_SHEETS: usize = 4;

/// A sheet as the page hands it over.
pub struct Sheet {
    /// The plan's origin, ECEF, m, and its east and north.
    pub origin: DVec3,
    pub east: DVec3,
    pub north: DVec3,
    /// West, south, east and north of everything on it, m.
    pub bounds: [f32; 4],
    /// The packed form: `landmark::paint::Packed`.
    pub words: Vec<u32>,
}

/// Mirrors `PaintSheet` in paint.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct SheetUniform {
    pub origin: [f32; 4],
    pub east: [f32; 4],
    pub north: [f32; 4],
    pub bounds: [f32; 4],
}

/// Mirrors `Paints` in paint.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Uniform {
    pub count: [u32; 4],
    pub base: [u32; 4],
    pub sheets: [SheetUniform; MAX_SHEETS],
}
