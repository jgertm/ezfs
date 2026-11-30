//! An airport's pavement and the paint on it, as the renderer takes
//! it: the chunks of a level of `landmark::paving`, each drawn with the
//! tile of roads it lies on, for the street lights' light at night
//! (`render/shaders/pavement.wgsl`).

use glam::DVec3;

use crate::RoadsDraw;

/// The bytes of a vertex: `landmark::paving::Vertex::BYTES`, which the
/// page holds to this.
pub const VERTEX_BYTES: usize = 48;

/// The chunks of one level.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    /// How far below the finest ground the level may lie, m: none, as
    /// `landmark::paving` lays it, but what the window allows for.
    pub below: f32,
    pub chunks: Vec<Chunk>,
}

#[derive(Clone, Debug)]
pub struct Chunk {
    pub origin: DVec3,
    /// `VERTEX_BYTES` a vertex, as `landmark::paving` writes them.
    pub vertices: Vec<u8>,
    pub indices: Vec<u32>,
    /// The first index of the paint.
    pub paint: u32,
    /// How the chunk's `grid`, its place in its tile east and north,
    /// changes with a metre east, north and up in ECEF: the vertex
    /// shader moves it with a vertex it pushes out.
    pub grid_per_metre: [[f32; 3]; 2],
}

/// A chunk to draw: the key its level was uploaded under, which of its
/// chunks, and the tile of roads to light it from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Draw {
    pub key: u64,
    pub chunk: usize,
    pub roads: Option<RoadsDraw>,
    /// Drawn for its depth before the terrain too (`Draw::PavementDepth`
    /// in gpu.rs), where it covers whole pixels.
    pub depth: bool,
}
