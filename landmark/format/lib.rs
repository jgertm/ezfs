//! The formats every landmark shares, and the frame and provenance of
//! their plans: what the page reads and every generator writes.
//!
//! - `plan`: the spatial frame a landmark is planned in.
//! - `basis`: what a number of a plan rests on.
//! - `mesh`: a landmark's shape at one level of detail, as the page
//!   downloads it.
//! - `occlusion`: how much of the sky each vertex of a shape sees past
//!   the shape itself, baked into it.
//! - `index`: the list of landmarks the page reads.
//! - `bridges`: every bridge of the map as the page draws them.
//! - `paving`: the levels of an airport's pavement as meshes, as the
//!   page reads them (`landmark_paving` makes them).
//!
//! The modules are `landmark/src/`'s; `//landmark` re-exports them
//! with the rest.
#[path = "../src/basis.rs"]
pub mod basis;
#[path = "../src/bridges.rs"]
pub mod bridges;
#[path = "../src/index.rs"]
pub mod index;
#[path = "../src/mesh.rs"]
pub mod mesh;
#[path = "../src/occlusion.rs"]
pub mod occlusion;
#[path = "../src/paving_file.rs"]
pub mod paving;
#[path = "../src/plan.rs"]
pub mod plan;
