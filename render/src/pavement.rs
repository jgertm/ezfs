//! An airport's pavement and the paint on it, as the renderer takes
//! it: the chunks of a level of `landmark::paving`, each drawn with the
//! tile of roads it lies on, for the street lights' light at night
//! (`render/shaders/pavement.wgsl`).

use crate::shadow::Bounds;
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
/// plan is paved, how light that is (`TONE_MOST`), white and yellow, with its levels of detail.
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
    /// The triangles, square by square: each square's pavement, the
    /// fringes of its edges and its paint. After those of the last, the
    /// pavement again, square by square, alone: what is drawn for its
    /// depth. Then the skirts, square by square: from the sides of a square
    /// where the pavement goes on in the next, straight down. Squares side
    /// by side may be drawn at different levels, whose heights differ by
    /// under a pixel, and the skirt is what is seen between them.
    pub indices: Vec<u32>,
    /// Where each square begins in the first list, and where the last
    /// ends; and the same in the second and the third.
    pub all: Vec<u32>,
    pub body: Vec<u32>,
    pub skirts: Vec<u32>,
    /// About each square, from the chunk's origin along the vertical there, with what its edges may be pushed out by.
    pub squares: Vec<Bounds>,
    /// Each square's triangles of the first list in parts, in their order: the
    /// pavement by where it is, then the paint by where it is. None where the
    /// square is drawn whole.
    pub parts: Vec<Vec<Part>>,
    /// How the chunk's `grid`, its place in its tile east and north,
    /// changes with a metre east, north and up in ECEF: the vertex
    /// shader moves it with a vertex it pushes out.
    pub grid_per_metre: [[f32; 3]; 2],
}

/// Triangles near each other: where they end in the chunk's indices.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub end: u32,
    pub about: Bounds,
}

/// Some of a chunk to draw, in one draw: the key its level was uploaded
/// under, which of its chunks, the first of its squares and the one after
/// the last, and the tile of roads to light it from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Draw {
    pub key: u64,
    pub chunk: usize,
    pub squares: [usize; 2],
    pub roads: Option<RoadsDraw>,
    /// Drawn for its depth before the terrain too (`Draw::PavementDepth`
    /// in gpu.rs), where it covers whole pixels.
    pub depth: bool,
    /// Whether its airport's far mesh is drawn too, and the chunk hands
    /// over to it where a pixel's footprint along the view is long
    /// (pavement.wgsl, `far_share`).
    pub far: bool,
    /// The key of its airport's far mesh, if it has arrived: its field says
    /// how light the pavement is.
    pub field: Option<u64>,
}
