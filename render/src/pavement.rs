//! An airport's pavement and the paint on it, as the renderer takes
//! it: the chunks of a level of `landmark::paving`, each drawn with the
//! tile of roads it lies on, for the street lights' light at night
//! (`render/shaders/pavement.wgsl`).

use glam::DVec3;

use crate::RoadsDraw;

/// The bytes of a vertex: `landmark::paving::Vertex::BYTES`, which the
/// page holds to this.
pub const VERTEX_BYTES: usize = 48;

/// A far field's texel, m: `landmark_paving::far_field::TEXEL`, which
/// the page holds the files to: the hand-over (`FAR_ACROSS`) is made
/// for no coarser.
pub const FAR_TEXEL: f32 = 2.0;

/// The shortest sides of an outline the hand-over to the far field is
/// made for, m: pavement.wgsl's `FAR_SIDE`.
pub const FAR_SIDE: f64 = 5.0;

/// The narrowest paint the far field hands back to the mesh for while a
/// pixel resolves it across the view, m: pavement.wgsl's `FAR_ACROSS`.
pub const FAR_ACROSS: f64 = 1.7526;

/// The chunks of one level.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    /// How far below the finest ground the level may lie, m: none, as
    /// `landmark::paving` lays it, but what the window allows for.
    pub below: f32,
    pub chunks: Vec<Chunk>,
    /// An airport's far mesh's: the far field it draws
    /// (`landmark::paving::far`).
    pub field: Option<Field>,
}

/// An airport's far field: how much of each texel of a grid over its
/// plan is paved, light, white and yellow, with its levels of detail.
#[derive(Clone, Debug)]
pub struct Field {
    /// The plan's origin, ECEF, and its east and north.
    pub origin: DVec3,
    pub east: [f32; 3],
    pub north: [f32; 3],
    /// The grid's south-west corner in the plan, m, and its texel.
    pub west: f32,
    pub south: f32,
    pub texel: f32,
    pub width: u32,
    pub height: u32,
    /// Each level's texels, row by row from the south, as RGBA8.
    pub levels: Vec<Vec<[u8; 4]>>,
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
    /// Whether its airport's far mesh is drawn too, and the chunk hands
    /// over to it where a pixel's footprint along the view is long
    /// (pavement.wgsl, `far_share`).
    pub far: bool,
}
