//! Draws the world with wgpu. Knows nothing about the simulation; the
//! caller describes each frame with a `View`.
//!
//! A frame is a short list of passes (`gpu::PASSES`). The scene is drawn
//! in linear light and physical units into a floating-point target, and a
//! last pass applies the tone curve and writes the surface. See
//! `shaders/common.wgsl` for the units and `shaders/tonemap.wgsl` for the
//! curve.
//!
//! Positions and directions are in earth-centred (ECEF) axes. Positions
//! are absolute and in f64; everything sent to the GPU is relative to the
//! camera. The aircraft is a `model::Model`, in its own frame: x right, y
//! up, z back, from an origin the model chooses.

mod gpu;
pub mod shader;
pub mod terrain;

use glam::{DVec2, DVec3, Mat4, Quat, Vec3};

pub use gpu::Renderer;

/// WGSL sources. `common` is prepended to `world`, `terrain` and
/// `aircraft`, which draw the scene; `tonemap` stands alone. All of them
/// go through `shader::preprocess`.
#[derive(Clone, Debug)]
pub struct Shaders {
    pub common: String,
    pub world: String,
    pub terrain: String,
    pub aircraft: String,
    pub tonemap: String,
}

/// A terrain tile's mesh: `terrain::VERTICES` vertices in the order
/// `terrain` describes, relative to `origin`.
pub struct TileMesh {
    pub origin: DVec3,
    pub vertices: Vec<terrain::TerrainVertex>,
}

/// A terrain tile to draw this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileDraw {
    /// The key the tile's mesh was uploaded under.
    pub key: u64,
    /// How to draw each quadrant: south-west, south-east, north-west,
    /// north-east. One of `terrain::STRIDES`, or 0 to leave it out.
    pub strides: [usize; 4],
}

/// Everything that changes from frame to frame.
#[derive(Clone, Debug)]
pub struct View {
    pub camera_pos: DVec3,
    pub camera_rot: Quat,
    /// Vertical field of view, rad.
    pub fov_y: f32,
    /// Where the origin of the aircraft's model is, and how its axes lie.
    pub aircraft_pos: DVec3,
    pub aircraft_rot: Quat,
    /// Where each node of the model is: its own axes to the model's, as
    /// `model::pose` gives them.
    pub aircraft_nodes: Vec<Mat4>,
    /// Unit vector pointing at the sun.
    pub sun_dir: Vec3,
    /// The camera's exposure setting as an exposure value at ISO 100: see
    /// `exposure`.
    pub ev100: f32,
    pub ground: Ground,
    /// The terrain tiles to draw.
    pub terrain: Vec<TileDraw>,
}

/// The earth around the camera, as a sphere fitted to it there, and the
/// patterns drawn on the ground.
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

/// What scene luminance, cd/m², is multiplied by to give the value the
/// tone curve takes, for a camera set to the exposure value `ev100`.
///
/// This is the saturation-based speed of ISO 12232: a sensor at ISO 100
/// saturates at the luminance 1.2 * 2^EV100, which therefore maps to 1.
/// The 1.2 is 78 / (S q) with S = 100 and q = 0.65 for a typical lens.
/// Derived in Lagarde and de Rousiers, "Moving Frostbite to Physically
/// Based Rendering", SIGGRAPH 2014 course notes, in the section on the
/// physically based camera.
pub fn exposure(ev100: f32) -> f32 {
    1.0 / (1.2 * ev100.exp2())
}

/// The work one pass of a frame asked of the GPU.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PassStats {
    /// The pass's name in `gpu::PASSES`.
    pub name: &'static str,
    pub draw_calls: u32,
    pub triangles: u64,
    /// Pixels of the pass's colour target, and samples in each.
    pub pixels: u64,
    pub samples: u32,
    /// Bytes of render target the pass writes if every sample of every
    /// target it has is written once: colour, depth, and the target the
    /// colour is resolved into.
    pub bytes_written: u64,
    /// The GPU time of the pass, ms, where it can be measured: WebGPU
    /// with the `timestamp-query` feature.
    ///
    /// It is the time of an earlier frame: the GPU answers a few frames
    /// after it is asked. Each measurement is reported once, in the
    /// frame it arrives in, and this is None in the frames between and
    /// wherever nothing is measured. Browsers round it: `gpu::Timing`
    /// says how.
    pub gpu_ms: Option<f64>,
}

/// One kind of thing a pass draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawStats {
    pub name: &'static str,
    /// The name of the pass it is drawn in.
    pub pass: &'static str,
    /// The size of its fragment shader.
    pub cost: shader::FragmentCost,
    /// How many times over its pass's target the draw's fragments were
    /// shaded: 0.4 if it shaded 40% of the samples once. Always known
    /// for a draw that fills its target. For the others it is counted
    /// when asked for (`Renderer::count_fragments`) and reported once,
    /// in the frame the count arrives in.
    pub coverage: Option<f64>,
}

/// How much work a frame asked of the GPU, and how much memory the
/// renderer holds there. These counts are the same on every machine, so
/// they can be budgeted where frame time cannot be measured.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// One entry per pass, in the order they ran. Empty when nothing was
    /// drawn.
    pub passes: Vec<PassStats>,
    /// One entry per kind of thing drawn, in the order they were.
    pub draws: Vec<DrawStats>,
    /// Terrain tiles with a mesh on the GPU, drawn or not.
    pub tiles_held: u32,
    /// Bytes of render targets: every sample of every target the passes
    /// draw into, except the surface, which the browser owns.
    pub target_bytes: u64,
    /// Bytes of vertex and of index buffers: the terrain tiles held and
    /// the aircraft.
    pub vertex_bytes: u64,
    pub index_bytes: u64,
    /// GPU time from the start of the first pass to the end of the last,
    /// ms, in a frame that reports pass times. Not their sum: on a GPU
    /// that defers a pass's work the passes' times overlap.
    pub gpu_frame_ms: Option<f64>,
}

impl Stats {
    pub fn draw_calls(&self) -> u32 {
        self.passes.iter().map(|pass| pass.draw_calls).sum()
    }

    pub fn triangles(&self) -> u64 {
        self.passes.iter().map(|pass| pass.triangles).sum()
    }

    /// Everything the renderer holds on the GPU that is counted, bytes.
    pub fn memory_bytes(&self) -> u64 {
        self.target_bytes + self.vertex_bytes + self.index_bytes
    }

    /// The GPU time of the frame, ms, in a frame that reports it: see
    /// `gpu_frame_ms`.
    pub fn gpu_ms(&self) -> Option<f64> {
        self.gpu_frame_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sunny 16 rule: f/16 at 1/100 s and ISO 100 is EV 14.64, and a
    /// sensor there saturates at 78 / (100 * 0.65) * 16^2 * 100 cd/m^2.
    #[test]
    fn exposure_is_the_saturation_based_one() {
        let ev100 = (16.0f32 * 16.0 * 100.0).log2();
        let saturation = 78.0 / (100.0 * 0.65) * 16.0 * 16.0 * 100.0;
        assert!((exposure(ev100) * saturation - 1.0).abs() < 1e-5);
    }
}
